//! Chiamate dei programmi. Ogni argomento può essere errato o ostile.
//!
//! Le funzioni lavorano sul processo corrente. I suoi altri thread possono cambiarne memoria e handle
//! anche durante una chiamata: ogni controllo vale solo finché si tiene il blocco, e ciò che fallisce
//! dopo danneggia soltanto il programma.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;
use core::time::Duration;

use nova_abi::{
    Call, CallError, DEFAULT_STACK_PAGES, DevicePort, FOREVER, INTERRUPTION, MANY_THREADS,
    MAX_DATA, MAX_HANDLES, MAX_LOG, MAX_NOTE, MAX_RANDOM, MAX_RECORD, MAX_RECORD_HANDLES,
    MAX_SHARED_MEMORY, MAX_STACK_PAGES, MAX_WAIT, MESSAGE_VERSION, MessageHeader, Outcome,
    PROCESS_THREADS, PagesHeader, PlacedAccess, Priority, Profile, RECORD_VERSION, RecordHeader,
    Rights, START_VERSION, ScreenMode, StartHeader, THREAD_VERSION, ThreadHeader, Usage,
    WITH_DESCENDANTS, encode,
};
use nova_elf::Program;
use nova_hal::{PAGE_SIZE, Redirection, SystemCall};
use nova_memory::RangeError;
use nova_scheduler::{Class, Limits, WINDOW};
use nova_speculation::barrier;

use super::{Launch, Process, ProcessError, finish_current, launch, load};
use crate::channel::{Endpoint, Message, Received, SendError};
use crate::device::Control;
use crate::entropy;
use crate::memory::{self, MemoryError, USER_END};
use crate::object::{
    self, Capability, ContentCharge, Event, Object, SharedMemory, SharedPages, ThreadEnd,
};
use crate::pipe::{self, Closed};
use crate::queue::{self, Record, Taken, Taker};
use crate::suspend;
use crate::threads::{self, Interruption, SpawnError};
use crate::time;
use crate::wait::{WaitError, Waiters, wait_for};

pub(super) fn handle(call: SystemCall) -> u64 {
    // Una chiamata può durare a lungo: gli altri thread devono poter girare.
    nova_hal::enable_interrupts();
    let [first, second, third] = call.arguments;
    let Some(number) = Call::from_number(call.number) else {
        return encode(Err(CallError::UnknownCall));
    };
    // La chiamata si sceglie da una tabella: un numero errato non deve uscirne nemmeno in anticipo.
    barrier();
    if number == Call::Exit {
        finish_current(Outcome::Exited(first as u32));
    }
    if number == Call::ExitThread {
        threads::leave_program();
    }
    if !number.is_open_to_confined()
        && threads::with_current_program(|process| process.is_confined.load(Ordering::SeqCst))
    {
        return encode(Err(CallError::Rights));
    }
    encode(threads::with_current_program(|process| match number {
        // Già gestite: non possono terminare qui, dove il processo è in uso.
        Call::Exit | Call::ExitThread => Ok(0),
        Call::Log => process.log(first, second),
        Call::Yield => {
            threads::yield_now();
            Ok(0)
        }
        Call::Sleep => sleep(first),
        Call::Now => Ok(time::now_nanos()),
        Call::Map => process
            .space
            .lock()
            .add(first)
            .map_err(|error| match error {
                MemoryError::Range(RangeError::Invalid) => CallError::Argument,
                _ => CallError::Memory,
            }),
        Call::Unmap => {
            let result = process.space.lock().remove(first, second);
            result.map(|_| 0).map_err(address_error)
        }
        Call::PlaceMemory => {
            let access = PlacedAccess::decode(third).ok_or(CallError::Argument)?;
            let result = process.space.lock().place(first, second, access);
            result.map(|()| 0).map_err(|error| match error {
                MemoryError::OutOfFrames => CallError::Memory,
                _ => CallError::Address,
            })
        }
        Call::ProtectMemory => {
            let access = PlacedAccess::decode(third).ok_or(CallError::Argument)?;
            let result = process.space.lock().protect(first, second, access);
            result.map(|()| 0).map_err(address_error)
        }
        Call::RedirectCalls => {
            let redirection = match first {
                0 => None,
                entry => Some(Redirection::new(entry, second).ok_or(CallError::Address)?),
            };
            threads::set_redirection(redirection);
            Ok(0)
        }
        Call::InterruptProgram => process.interrupt_program(first, second),
        Call::GetInterrupted => {
            let position = threads::interrupted();
            let numbers = [position.instruction, position.stack, position.flags];
            process.write(first, numbers.map(u64::to_le_bytes).as_flattened())?;
            Ok(0)
        }
        Call::Close => {
            let capability = process.handles.lock().remove(first)?;
            drop(capability);
            Ok(0)
        }
        Call::Duplicate => process.duplicate(first, second),
        Call::Revoke => process.revoke(first),
        Call::CreateEvent => {
            let charge = process.account.charge().ok_or(CallError::Limit)?;
            process.add_object(Object::Event(Event::new(charge)))
        }
        Call::Signal => match process.object(first, Rights::SIGNAL)? {
            Object::Event(event) => {
                event.signal();
                Ok(0)
            }
            _ => Err(CallError::Handle),
        },
        Call::Wait => process.wait_for_objects(first, second, third),
        Call::CreateChannel => process.create_channel(first),
        Call::Send => process.send(first, second, third),
        Call::Receive => process.receive(first, second, third),
        Call::Start => process.start(first, second),
        Call::Stop => {
            let child = process.child(first, Rights::STOP)?;
            match second {
                0 => child.kill(),
                WITH_DESCENDANTS => child.kill_with_descendants(),
                _ => return Err(CallError::Argument),
            }
            Ok(0)
        }
        Call::GetOutcome => {
            let child = process.child(first, Rights::WAIT)?;
            if child.has_ended() {
                Ok(child.outcome().encode())
            } else {
                Err(CallError::Busy)
            }
        }
        Call::GetUsage => {
            process.check_writable(second, Usage::LENGTH)?;
            let usage = if first == 0 {
                process.usage().ok_or(CallError::Closed)?
            } else {
                match process.object(first, Rights::READ)? {
                    Object::Process(process) => process.usage().ok_or(CallError::Closed)?,
                    Object::Machine => machine_usage(),
                    _ => return Err(CallError::Handle),
                }
            };
            process.write(second, &usage.encode())?;
            Ok(0)
        }
        Call::OpenDevice => process.open_device(first),
        Call::ReadConfiguration => match process.object(first, Rights::NONE)? {
            Object::Device(device) => device.read_configuration(second).map(u64::from),
            Object::Control(control) => control.device().read_configuration(second).map(u64::from),
            _ => Err(CallError::Handle),
        },
        Call::MapRegisters => {
            process.check_writable(third, 8)?;
            let (address, length) = process.control(first)?.map_region(&process.space, second)?;
            process.write(third, &length.to_le_bytes())?;
            Ok(address)
        }
        Call::MapScreen => {
            process.check_writable(second, ScreenMode::LENGTH)?;
            let control = process.control(first)?;
            let mode = control.screen_mode()?;
            let address = match third {
                0 => control.map_screen(&process.space)?,
                1 => 0,
                _ => return Err(CallError::Argument),
            };
            process.write(second, &mode.encode())?;
            Ok(address)
        }
        Call::ReadPort => {
            let port = DevicePort::from_number(second).ok_or(CallError::Argument)?;
            process.control(first)?.read_port(port).map(u64::from)
        }
        Call::WritePort => {
            let port = DevicePort::from_number(second).ok_or(CallError::Argument)?;
            let value = u8::try_from(third).map_err(|_| CallError::Argument)?;
            process.control(first)?.write_port(port, value)?;
            Ok(0)
        }
        Call::WatchMemory => process.watch_memory(first, second, third),
        Call::Random => {
            let length = usize::try_from(second).map_err(|_| CallError::Argument)?;
            let mut buffer = [0; MAX_RANDOM];
            let target = match length {
                1..=MAX_RANDOM => &mut buffer[..length],
                _ => return Err(CallError::Argument),
            };
            process.check_writable(first, length)?;
            if !entropy::fill(target) {
                return Err(CallError::Unavailable);
            }
            process.write(first, target)?;
            Ok(0)
        }
        Call::ConnectInterrupt => {
            let control = process.control(first)?;
            if process.handles.lock().available() == 0 {
                return Err(CallError::Limit);
            }
            let event = Event::new(process.account.charge().ok_or(CallError::Limit)?);
            control.connect(second, &event)?;
            process.add_object(Object::Event(event))
        }
        Call::MapDeviceMemory => {
            process.check_writable(third, 8)?;
            let (address, target) = process.control(first)?.allocate(&process.space, second)?;
            process.write(third, &target.to_le_bytes())?;
            Ok(address)
        }
        Call::CreateMemory => process.create_memory(first),
        Call::MapMemory => process.map_memory(first, second, third),
        Call::AttachMemory => {
            let control = process.control(first)?;
            let (memory, write) = process.memory(second)?;
            let budget = process.space.lock().budget().ok_or(CallError::Memory)?;
            control.attach(memory, write, budget)
        }
        Call::DetachMemory => {
            process.control(first)?.detach(second)?;
            Ok(0)
        }
        Call::GetMemoryAddress => process.control(first)?.translate(second, third),
        Call::CreateThread => process.create_thread(first),
        Call::WaitAddress => process.wait_address(first, second, third),
        Call::WakeAddress => {
            let limit = match second {
                0 => usize::MAX,
                limit => usize::try_from(limit).unwrap_or(usize::MAX),
            };
            let shared = process.space.lock().shared_position(first);
            Ok(match shared {
                Some((pages, position)) => pages.addresses.wake(position, limit),
                None => process.addresses.wake(first, limit),
            } as u64)
        }
        Call::CreatePipe => process.create_pipe(first),
        Call::ReadPipe => process.read_pipe(first, second, third),
        Call::WritePipe => process.write_pipe(first, second, third),
        Call::CreateQueue => process.create_queue(first),
        Call::SendRecord => process.send_record(first, second),
        Call::TakeRecord => process.take_record(first, second),
        Call::CreatePages => process.create_pages(),
        Call::PlacePages => process.place_pages(first),
        Call::SealPages => process.seal_pages(first),
        Call::Confine => process.confine(),
        Call::CreateProgram => process.create_program(first, second),
        Call::Date => time::date().ok_or(CallError::Unavailable),
        Call::CorrectDate => match process.object(first, Rights::WRITE)? {
            Object::Machine => time::correct_date(second.cast_signed()).map(|()| 0),
            _ => Err(CallError::Handle),
        },
        Call::SetProfile => {
            let profile = Profile::from_number(second).ok_or(CallError::Argument)?;
            match process.object(first, Rights::WRITE)? {
                Object::Machine => threads::set_profile(profile),
                _ => return Err(CallError::Handle),
            }
            Ok(0)
        }
        Call::SetFocus => {
            match process.object(first, Rights::FOCUS)? {
                Object::Machine => {}
                _ => return Err(CallError::Handle),
            }
            if second == 0 {
                threads::set_focus(None);
                return Ok(0);
            }
            match process.object(second, Rights::NONE)? {
                Object::Process(process) => Ok(process.set_focus().into()),
                _ => Err(CallError::Handle),
            }
        }
        Call::Suspend => {
            match process.object(first, Rights::WRITE)? {
                Object::Machine => {}
                _ => return Err(CallError::Handle),
            }
            match second {
                0 if suspend::is_available() => {}
                0 => return Err(CallError::Unavailable),
                1 => suspend::suspend()?,
                _ => return Err(CallError::Argument),
            }
            Ok(0)
        }
        Call::SetThreadPointer => {
            if first >= USER_END {
                return Err(CallError::Address);
            }
            threads::set_pointer(first);
            Ok(0)
        }
    }))
}

fn machine_usage() -> Usage {
    let (processors, busy) = threads::processors();
    let (free, total) = memory::frames();
    Usage {
        processor: busy,
        pages: (total - free) as u64,
        limit: total as u64,
        processors: processors as u64,
    }
}

fn address_error(_: MemoryError) -> CallError {
    CallError::Address
}

fn timeout(nanoseconds: u64) -> Option<Duration> {
    (nanoseconds != FOREVER).then(|| Duration::from_nanos(nanoseconds))
}

/// Attende un risultato. Se il programma deve terminare il valore restituito non conta: non
/// tornerà in esecuzione.
fn wait<T>(
    objects: &[&Waiters],
    nanoseconds: u64,
    check: impl FnMut() -> Option<Result<T, CallError>>,
) -> Result<T, CallError> {
    match wait_for(objects, timeout(nanoseconds), check) {
        Ok(result) => result,
        Err(error) => Err(wait_error(error)),
    }
}

fn wait_error(error: WaitError) -> CallError {
    match error {
        WaitError::TimedOut | WaitError::Stopped => CallError::TimedOut,
        WaitError::Busy => CallError::Busy,
    }
}

/// Byte copiati insieme tra un flusso e un programma.
const PART: usize = 1024;
/// Dimensione massima del file di un programma.
const MAX_PROGRAM: usize = 8 * 1024 * 1024;

/// Byte da trasferire in una chiamata: chi ne chiede di più continua con un'altra.
fn pipe_length(length: u64) -> Result<usize, CallError> {
    match usize::try_from(length).unwrap_or(usize::MAX) {
        0 => Err(CallError::Argument),
        length => Ok(length.min(pipe::CAPACITY)),
    }
}

fn sleep(nanoseconds: u64) -> Result<u64, CallError> {
    match wait::<()>(&[], nanoseconds, || None) {
        Err(CallError::TimedOut) => Ok(0),
        Err(error) => Err(error),
        Ok(()) => Ok(0),
    }
}

impl Process {
    fn log(&self, address: u64, length: u64) -> Result<u64, CallError> {
        let mut buffer = [0; MAX_LOG];
        let text = usize::try_from(length)
            .ok()
            .and_then(|length| buffer.get_mut(..length))
            .ok_or(CallError::Argument)?;
        self.read(address, text)?;
        let text = core::str::from_utf8(text).map_err(|_| CallError::Argument)?;
        // Un programma non deve poter imitare altre righe o comandare il terminale.
        if text.chars().any(char::is_control) {
            return Err(CallError::Argument);
        }
        println!("[processo {}] {text}", self.id);
        Ok(0)
    }

    fn read(&self, address: u64, target: &mut [u8]) -> Result<(), CallError> {
        let mut space = self.space.lock();
        space.read(address, target).map_err(address_error)
    }

    fn write(&self, address: u64, source: &[u8]) -> Result<(), CallError> {
        let mut space = self.space.lock();
        space.write(address, source).map_err(address_error)
    }

    fn check_writable(&self, address: u64, length: usize) -> Result<(), CallError> {
        let mut space = self.space.lock();
        space.check_writable(address, length).map_err(address_error)
    }

    /// L'oggetto indicato da un handle, dopo averne controllato validità e diritti.
    fn object(&self, handle: u64, rights: Rights) -> Result<Object, CallError> {
        let handles = self.handles.lock();
        let object = handles.get(handle)?.check(rights)?;
        Ok(object.clone())
    }

    fn endpoint(&self, handle: u64, rights: Rights) -> Result<Arc<Endpoint>, CallError> {
        match self.object(handle, rights)? {
            Object::Endpoint(endpoint) => Ok(endpoint),
            _ => Err(CallError::Handle),
        }
    }

    fn child(&self, handle: u64, rights: Rights) -> Result<Arc<Self>, CallError> {
        match self.object(handle, rights)? {
            Object::Process(process) => Ok(process),
            _ => Err(CallError::Handle),
        }
    }

    /// Avvia un programma con risorse sottratte a questo processo. In caso di errore l'handle da
    /// consegnare resta al suo posto, tranne se il primo thread non parte.
    fn start(self: &Arc<Self>, program: u64, address: u64) -> Result<u64, CallError> {
        const KNOWN: u32 = StartHeader::CAN_PLACE
            | StartHeader::COPY_PLACED
            | StartHeader::SHARE_PAGES
            | StartHeader::MANY_THREADS;
        let mut bytes = [0; StartHeader::SIZE];
        self.read(address, &mut bytes)?;
        let header = StartHeader::from_bytes(&bytes);
        if header.version != START_VERSION {
            return Err(CallError::Version);
        }
        let has = |flag| header.flags & flag != 0;
        let can_place = has(StartHeader::CAN_PLACE);
        let is_copy = has(StartHeader::COPY_PLACED);
        if header.stack_pages > MAX_STACK_PAGES
            || header.handle != 0 && header.handle == program
            || header.flags & !KNOWN != 0
            || is_copy && !can_place
            // Chi chiede più thread dice quanti.
            || has(StartHeader::MANY_THREADS) && header.threads == 0
        {
            return Err(CallError::Argument);
        }
        if is_copy && !self.space.lock().can_place() {
            return Err(CallError::Rights);
        }
        let priority = Priority::from_number(header.priority).ok_or(CallError::Argument)?;
        let is_supervisor = priority == Priority::Supervisor;
        let class = match priority {
            Priority::Realtime | Priority::Supervisor if !self.is_supervisor => {
                return Err(CallError::Rights);
            }
            Priority::Realtime => Class::Realtime,
            Priority::Inherited | Priority::Supervisor => self.class,
            // Una classe maggiore è meno urgente.
            Priority::Background => self.class.max(Class::Background),
            Priority::Idle => Class::Idle,
        };
        let limits = (header.threads != 0 || header.processor != 0).then(|| Limits {
            threads: match header.threads {
                0 => usize::MAX,
                threads => threads as usize,
            },
            time: (header.processor != 0).then(|| WINDOW / 1000 * u64::from(header.processor)),
        });
        let Object::Program(program) = self.object(program, Rights::START)? else {
            return Err(CallError::Handle);
        };
        let file = Program::parse(program.file()).map_err(|_| CallError::Program)?;
        // Senza un handle da cedere serve un posto libero per quello del processo.
        if header.handle == 0 && self.handles.lock().available() == 0 {
            return Err(CallError::Limit);
        }
        let charge = self.account.charge().ok_or(CallError::Limit)?;
        let budget = usize::try_from(header.pages)
            .ok()
            .and_then(|pages| {
                let space = self.space.lock();
                if has(StartHeader::SHARE_PAGES) {
                    space.share_budget(pages)
                } else {
                    space.split_budget(pages)
                }
            })
            .ok_or(CallError::Memory)?;
        let mut image =
            load(&file, header.stack_pages, can_place, budget).map_err(|_| CallError::Memory)?;
        if is_copy {
            image
                .copy_placed(&self.space)
                .map_err(|_| CallError::Memory)?;
        }
        let capability = match header.handle {
            0 => None,
            handle => {
                let mut handles = self.handles.lock();
                handles.get(handle)?.check(Rights::TRANSFER)?;
                Some(handles.remove(handle)?)
            }
        };
        let process = launch(
            image,
            Launch {
                arguments: header.arguments,
                capability,
                max_threads: if has(StartHeader::MANY_THREADS) {
                    header.threads.min(MANY_THREADS)
                } else if has(StartHeader::SHARE_PAGES) {
                    self.max_threads as u32
                } else {
                    PROCESS_THREADS
                },
                class,
                is_supervisor,
                limits,
                charge,
                parent: Some(Arc::clone(self)),
            },
        )
        .map_err(|error| match error {
            ProcessError::Thread(SpawnError::TooManyThreads) => CallError::Limit,
            _ => CallError::Memory,
        })?;
        self.add_object(Object::Process(process))
    }

    fn create_thread(self: &Arc<Self>, address: u64) -> Result<u64, CallError> {
        let mut bytes = [0; ThreadHeader::SIZE];
        self.read(address, &mut bytes)?;
        let header = ThreadHeader::from_bytes(&bytes);
        if header.version != THREAD_VERSION {
            return Err(CallError::Version);
        }
        if header.stack_pages > MAX_STACK_PAGES {
            return Err(CallError::Argument);
        }
        // Il processore rifiuterebbe altri indirizzi quando è ancora nel kernel.
        if header.entry >= USER_END {
            return Err(CallError::Address);
        }
        let stack_pages = match header.stack_pages {
            0 => DEFAULT_STACK_PAGES,
            pages => pages,
        };
        // Prima l'handle: se poi il thread non parte si può ancora togliere.
        let end = ThreadEnd::new(self.account.charge().ok_or(CallError::Limit)?);
        let handle = self.add_object(Object::Thread(Arc::clone(&end)))?;
        let stack_size = u64::from(stack_pages) * PAGE_SIZE;
        let result = self.start_thread(header.entry, header.arguments, stack_size, end);
        if result.is_err() {
            let capability = self.handles.lock().remove(handle);
            drop(capability);
            return Err(CallError::Memory);
        }
        Ok(handle)
    }

    fn wait_address(
        &self,
        address: u64,
        expected: u64,
        nanoseconds: u64,
    ) -> Result<u64, CallError> {
        let expected = u32::try_from(expected).map_err(|_| CallError::Argument)?;
        let check = || match self.space.lock().read_atomic(address) {
            Ok(value) if value == expected => None,
            Ok(_) => Some(Ok(0)),
            Err(error) => Some(Err(address_error(error))),
        };
        let shared = self.space.lock().shared_position(address);
        // Anche i thread di altri processi possono attendere lo stesso valore, a un altro indirizzo.
        let (waiters, key) = match &shared {
            Some((pages, position)) => (&pages.addresses, *position),
            None => (&self.addresses, address),
        };
        match waiters.wait(key, timeout(nanoseconds), check) {
            Ok(result) => result.unwrap_or(Ok(0)),
            Err(error) => Err(wait_error(error)),
        }
    }

    fn open_device(&self, handle: u64) -> Result<u64, CallError> {
        let (device, allow_memory) = {
            let handles = self.handles.lock();
            let capability = handles.get(handle)?;
            let Object::Device(device) = capability.check(Rights::OPEN)? else {
                return Err(CallError::Handle);
            };
            let allow = capability.rights().contains(Rights::USE_MEMORY);
            (Arc::clone(device), allow)
        };
        if self.handles.lock().available() == 0 {
            return Err(CallError::Limit);
        }
        let charge = self.account.charge().ok_or(CallError::Limit)?;
        self.add_object(Object::Control(Control::open(
            &device,
            allow_memory,
            charge,
        )?))
    }

    fn control(&self, handle: u64) -> Result<Arc<Control>, CallError> {
        match self.object(handle, Rights::NONE)? {
            Object::Control(control) => Ok(control),
            _ => Err(CallError::Handle),
        }
    }

    fn create_memory(&self, length: u64) -> Result<u64, CallError> {
        if length == 0 || length > MAX_SHARED_MEMORY || !length.is_multiple_of(PAGE_SIZE) {
            return Err(CallError::Argument);
        }
        if self.handles.lock().available() == 0 {
            return Err(CallError::Limit);
        }
        let charge = self.account.charge().ok_or(CallError::Limit)?;
        let budget = self.space.lock().budget().ok_or(CallError::Memory)?;
        let memory = SharedMemory::new(length, &budget, charge).map_err(|_| CallError::Memory)?;
        self.add_object(Object::Memory(memory))
    }

    /// Memoria condivisa leggibile con l'handle indicato, e se si può anche scrivere.
    fn memory(&self, handle: u64) -> Result<(Arc<SharedMemory>, bool), CallError> {
        let handles = self.handles.lock();
        let capability = handles.get(handle)?;
        match capability.check(Rights::READ)? {
            Object::Memory(memory) => {
                let write = capability.rights().contains(Rights::WRITE);
                Ok((Arc::clone(memory), write))
            }
            _ => Err(CallError::Handle),
        }
    }

    fn map_memory(&self, handle: u64, write: u64, target: u64) -> Result<u64, CallError> {
        self.check_writable(target, 8)?;
        let (memory, can_write) = self.memory(handle)?;
        let write = match write {
            0 => false,
            1 if can_write => true,
            1 => return Err(CallError::Rights),
            _ => return Err(CallError::Argument),
        };
        let address = self.space.lock().add_shared_memory(&memory, write);
        let address = address.map_err(|_| CallError::Memory)?;
        self.write(target, &memory.length().to_le_bytes())?;
        Ok(address)
    }

    fn add_object(&self, object: Object) -> Result<u64, CallError> {
        let rights = object.initial_rights();
        self.insert(Capability::new(object, rights))
    }

    fn insert(&self, capability: Capability) -> Result<u64, CallError> {
        let mut handles = self.handles.lock();
        if handles.available() == 0 {
            // L'eliminazione avviene dopo il rilascio del blocco.
            drop(handles);
            return Err(CallError::Limit);
        }
        // Una chiamata iniziata prima del recinto può finire dopo.
        if self.is_confined.load(Ordering::SeqCst) && !capability.object().is_open_to_confined() {
            drop(handles);
            return Err(CallError::Rights);
        }
        Ok(handles.insert(capability)?)
    }

    fn confine(&self) -> Result<u64, CallError> {
        let removed = {
            let mut handles = self.handles.lock();
            // I suoi registri resterebbero raggiungibili anche senza l'handle.
            let uses_a_device = handles
                .objects()
                .any(|object| matches!(object, Object::Control(_)));
            if uses_a_device {
                return Err(CallError::Busy);
            }
            let removed = handles.remove_unless(Object::is_open_to_confined)?;
            self.is_confined.store(true, Ordering::SeqCst);
            removed
        };
        // Fuori dal blocco: eliminare una capability può risvegliare altri thread.
        drop(removed);
        Ok(0)
    }

    fn duplicate(&self, handle: u64, rights: u64) -> Result<u64, CallError> {
        let rights = u32::try_from(rights).map_err(|_| CallError::Rights)?;
        let copy = self.handles.lock().get(handle)?.derive(Rights(rights))?;
        self.insert(copy)
    }

    fn revoke(&self, handle: u64) -> Result<u64, CallError> {
        let handles = self.handles.lock();
        let capability = handles.get(handle)?;
        let object = capability.check(Rights::DUPLICATE)?.clone();
        capability.revoke_derived();
        drop(handles);
        // Chi sta usando un handle revocato deve accorgersene.
        object.waiters().wake_all();
        Ok(0)
    }

    fn wait_for_objects(
        &self,
        address: u64,
        count: u64,
        nanoseconds: u64,
    ) -> Result<u64, CallError> {
        // Quasi tutti attendono pochi oggetti: non devono preparare lo spazio per il massimo.
        const FEW: usize = 16;
        match usize::try_from(count) {
            Ok(count @ 1..=FEW) => self.wait_for_some::<FEW>(address, count, nanoseconds),
            Ok(count @ 1..=MAX_WAIT) => self.wait_for_some::<MAX_WAIT>(address, count, nanoseconds),
            _ => Err(CallError::Argument),
        }
    }

    /// `MAX` è almeno `count`. Mai inserita in chi la chiama, che occuperebbe sempre lo stack del caso più grande.
    #[inline(never)]
    fn wait_for_some<const MAX: usize>(
        &self,
        address: u64,
        count: usize,
        nanoseconds: u64,
    ) -> Result<u64, CallError> {
        let mut bytes = [[0; 8]; MAX];
        self.read(address, bytes[..count].as_flattened_mut())?;
        let mut handles = [0; MAX];
        for (handle, bytes) in handles.iter_mut().zip(&bytes) {
            *handle = u64::from_le_bytes(*bytes);
        }
        let handles = &handles[..count];

        let mut objects = [const { None }; MAX];
        for (object, handle) in objects.iter_mut().zip(handles) {
            *object = Some(self.object(*handle, Rights::WAIT)?);
        }
        let mut waiters = [objects[0].as_ref().ok_or(CallError::Handle)?.waiters(); MAX];
        for (target, object) in waiters.iter_mut().zip(objects.iter().flatten()) {
            *target = object.waiters();
        }
        wait(&waiters[..count], nanoseconds, || {
            // Prima gli errori: un segnale consumato non deve andare perso.
            for handle in handles {
                if let Err(error) = self.object(*handle, Rights::WAIT) {
                    return Some(Err(error));
                }
            }
            let ready = |object: &Option<Object>| object.as_ref().is_some_and(Object::take_ready);
            let index = objects[..count].iter().position(ready)?;
            Some(Ok(index as u64))
        })
    }

    fn interrupt_program(&self, entry: u64, address: u64) -> Result<u64, CallError> {
        if entry == 0 {
            threads::set_interruption(None);
            return Ok(0);
        }
        let stack = threads::redirection().ok_or(CallError::Argument)?.stack;
        let mut bytes = [0; INTERRUPTION * 8];
        self.read(address, &mut bytes)?;
        let mut numbers = [0; INTERRUPTION];
        for (number, bytes) in numbers.iter_mut().zip(bytes.as_chunks().0) {
            *number = u64::from_le_bytes(*bytes);
        }
        let [first, second, deadline] = numbers;
        let mut events = [None, None];
        for (event, handle) in events.iter_mut().zip([first, second]) {
            if handle != 0 {
                *event = match self.object(handle, Rights::WAIT)? {
                    Object::Event(event) => Some(event),
                    _ => return Err(CallError::Handle),
                };
            }
        }
        threads::set_interruption(Some(Interruption {
            events,
            deadline,
            redirection: Redirection::new(entry, stack).ok_or(CallError::Address)?,
        }));
        Ok(0)
    }

    fn watch_memory(&self, handle: u64, low: u64, high: u64) -> Result<u64, CallError> {
        let event = match handle {
            0 => None,
            handle => match self.object(handle, Rights::SIGNAL)? {
                Object::Event(event) => Some(event),
                _ => return Err(CallError::Handle),
            },
        };
        let result = self.set_memory_watch(event, low, high);
        result.map(|()| 0).ok_or(CallError::Memory)
    }

    fn create_channel(&self, address: u64) -> Result<u64, CallError> {
        self.check_writable(address, 16)?;
        if self.handles.lock().available() < 2 {
            return Err(CallError::Limit);
        }
        let charge = self.account.charge().ok_or(CallError::Limit)?;
        let [first, second] = Endpoint::pair(charge).ok_or(CallError::Memory)?;
        let handles = [
            self.add_object(Object::Endpoint(first))?,
            self.add_object(Object::Endpoint(second))?,
        ];
        self.write(address, &handles[0].to_le_bytes())?;
        self.write(address + 8, &handles[1].to_le_bytes())?;
        Ok(0)
    }

    fn create_pipe(&self, address: u64) -> Result<u64, CallError> {
        self.check_writable(address, 16)?;
        if self.handles.lock().available() < 2 {
            return Err(CallError::Limit);
        }
        let charge = self.account.charge().ok_or(CallError::Limit)?;
        let pages = self
            .space
            .lock()
            .reserve(pipe::CAPACITY / PAGE_SIZE as usize);
        let (reader, writer) = pages
            .and_then(|pages| pipe::create(charge, pages))
            .ok_or(CallError::Memory)?;
        let handles = [
            self.add_object(Object::Reader(reader))?,
            self.add_object(Object::Writer(writer))?,
        ];
        self.write(address, &handles[0].to_le_bytes())?;
        self.write(address + 8, &handles[1].to_le_bytes())?;
        Ok(0)
    }

    fn read_pipe(&self, handle: u64, address: u64, length: u64) -> Result<u64, CallError> {
        let Object::Reader(reader) = self.object(handle, Rights::RECEIVE)? else {
            return Err(CallError::Handle);
        };
        let length = pipe_length(length)?;
        self.check_writable(address, length)?;
        let mut done = 0;
        while done < length {
            let mut part = [0; PART];
            let part = &mut part[..PART.min(length - done)];
            let count = match reader.read(part) {
                Ok(count) => count,
                Err(Closed) if done == 0 => return Err(CallError::Closed),
                Err(Closed) => 0,
            };
            if count == 0 {
                break;
            }
            self.write(address + done as u64, &part[..count])?;
            done += count;
        }
        if done == 0 {
            return Err(CallError::Busy);
        }
        Ok(done as u64)
    }

    fn write_pipe(&self, handle: u64, address: u64, length: u64) -> Result<u64, CallError> {
        let Object::Writer(writer) = self.object(handle, Rights::SEND)? else {
            return Err(CallError::Handle);
        };
        let length = pipe_length(length)?;
        let mut done = 0;
        while done < length {
            let mut part = [0; PART];
            let part = &mut part[..PART.min(length - done)];
            // Ciò che è già scritto resta valido: l'errore si vedrà alla prossima chiamata.
            let result = self.read(address + done as u64, part);
            let count = match result.map(|()| writer.write(part)) {
                Ok(Ok(count)) => count,
                Ok(Err(Closed)) if done == 0 => return Err(CallError::Closed),
                Err(error) if done == 0 => return Err(error),
                Ok(Err(Closed)) | Err(_) => break,
            };
            done += count;
            if count < part.len() {
                break;
            }
        }
        if done == 0 {
            return Err(CallError::Busy);
        }
        Ok(done as u64)
    }

    fn create_queue(&self, address: u64) -> Result<u64, CallError> {
        self.check_writable(address, 16)?;
        if self.handles.lock().available() < 2 {
            return Err(CallError::Limit);
        }
        let charge = self.account.charge().ok_or(CallError::Limit)?;
        let (taker, sender) = queue::create(charge);
        let handles = [
            self.add_object(Object::Taker(taker))?,
            self.add_object(Object::Sender(sender))?,
        ];
        self.write(address, handles.map(u64::to_le_bytes).as_flattened())?;
        Ok(0)
    }

    fn read_record_header(&self, address: u64) -> Result<RecordHeader, CallError> {
        let mut bytes = [0; RecordHeader::SIZE];
        self.read(address, &mut bytes)?;
        let header = RecordHeader::from_bytes(&bytes);
        match header.version {
            RECORD_VERSION => Ok(header),
            _ => Err(CallError::Version),
        }
    }

    /// Copia nel kernel memoria del programma, non più di `limit` byte.
    fn copy_in(&self, address: u64, length: u64, limit: usize) -> Result<Vec<u8>, CallError> {
        const STEP: usize = 16 * 1024;
        let length = usize::try_from(length)
            .ok()
            .filter(|length| *length <= limit)
            .ok_or(CallError::Size)?;
        let mut data = Vec::new();
        data.try_reserve_exact(length)
            .map_err(|_| CallError::Memory)?;
        data.resize(length, 0);
        // A parti, per non tenere a lungo il blocco della memoria.
        for (index, part) in data.chunks_mut(STEP).enumerate() {
            let start = address.checked_add((index * STEP) as u64);
            self.read(start.ok_or(CallError::Address)?, part)?;
        }
        Ok(data)
    }

    fn copy_out(&self, address: u64, data: &[u8]) -> Result<(), CallError> {
        const STEP: usize = 16 * 1024;
        for (index, part) in data.chunks(STEP).enumerate() {
            let start = address.checked_add((index * STEP) as u64);
            self.write(start.ok_or(CallError::Address)?, part)?;
        }
        Ok(())
    }

    fn send_record(&self, handle: u64, address: u64) -> Result<u64, CallError> {
        let header = self.read_record_header(address)?;
        if header.flags != 0 {
            return Err(CallError::Argument);
        }
        let Object::Sender(sender) = self.object(handle, Rights::SEND)? else {
            return Err(CallError::Handle);
        };
        let length = usize::try_from(header.length).map_err(|_| CallError::Size)?;
        if length > MAX_RECORD || header.handle_count > MAX_RECORD_HANDLES as u64 {
            return Err(CallError::Size);
        }
        // Se non c'è posto non serve copiare nulla.
        sender.check_room(length)?;
        let note = self.copy_in(header.note, header.note_length, MAX_NOTE)?;
        let numbers = self.copy_in(
            header.handles,
            header.handle_count * 8,
            8 * MAX_RECORD_HANDLES,
        )?;
        let size = length + note.len() + size_of::<Record>() + numbers.len() * 4;
        let content = ContentCharge::take(size).ok_or(CallError::Busy)?;
        let pages = self.space.lock().reserve(size.div_ceil(PAGE_SIZE as usize));
        let data = self.copy_in(header.data, header.length, MAX_RECORD)?;
        let mut record = Record::new(note, data, content, pages.ok_or(CallError::Memory)?);
        record.capabilities = self.take_handles(&numbers)?;
        let Err((error, record)) = sender.send(record) else {
            return Ok(0);
        };
        // Un altro thread ha preso il posto. Gli handle tornano a chi li ha inviati, forse con un altro numero.
        let mut numbers = numbers;
        for (number, capability) in numbers
            .as_chunks_mut()
            .0
            .iter_mut()
            .zip(record.capabilities)
        {
            *number = self.insert(capability).unwrap_or(0).to_le_bytes();
        }
        self.copy_out(header.handles, &numbers)?;
        Err(error.into())
    }

    /// Toglie al programma gli handle indicati, tutti o nessuno.
    fn take_handles(&self, numbers: &[u8]) -> Result<Vec<Capability>, CallError> {
        let numbers = || {
            let numbers = numbers.as_chunks().0.iter();
            numbers.map(|number| u64::from_le_bytes(*number))
        };
        let mut result = Vec::new();
        result
            .try_reserve_exact(numbers().len())
            .map_err(|_| CallError::Memory)?;
        let mut table = self.handles.lock();
        for (index, handle) in numbers().enumerate() {
            let object = table.get(handle)?.check(Rights::TRANSFER)?;
            if !queue::can_travel(object) || numbers().take(index).any(|other| other == handle) {
                return Err(CallError::Argument);
            }
        }
        for handle in numbers() {
            result.push(table.remove(handle)?);
        }
        Ok(result)
    }

    fn take_record(&self, handle: u64, address: u64) -> Result<u64, CallError> {
        let mut header = self.read_record_header(address)?;
        let has = |flag| header.flags & flag != 0;
        let (keeps_rest, peeks) = (has(RecordHeader::KEEP_REST), has(RecordHeader::PEEK));
        if header.flags & !(RecordHeader::KEEP_REST | RecordHeader::PEEK) != 0 {
            return Err(CallError::Argument);
        }
        let Object::Taker(taker) = self.object(handle, Rights::RECEIVE)? else {
            return Err(CallError::Handle);
        };
        let limit = |value: u64, limit: usize| value.min(limit as u64) as usize;
        let length = limit(header.length, MAX_RECORD);
        let note = limit(header.note_length, MAX_NOTE);
        let count = limit(header.handle_count, MAX_RECORD_HANDLES);
        self.check_writable(address, RecordHeader::SIZE)?;
        self.check_writable(header.data, length)?;
        if peeks {
            return self.peek_record(&taker, address, header, length);
        }
        self.check_writable(header.note, note)?;
        self.check_writable(header.handles, count * 8)?;
        let mut whole = 0;
        let taken = taker.take(keeps_rest.then_some(length), |record| {
            whole = record.rest().len();
            if record.note.len() > note || record.capabilities.len() > count {
                return Err(CallError::Size);
            }
            let available = self.handles.lock().available();
            (record.capabilities.len() <= available)
                .then_some(())
                .ok_or(CallError::Limit)
        });
        let mut portion = match taken {
            Taken::Value(portion) => portion?,
            Taken::Empty => return Err(CallError::Busy),
            Taken::Closed => return Err(CallError::Closed),
        };
        let data = &portion.data()[..portion.data().len().min(length)];
        self.copy_out(header.data, data)?;
        header.length = data.len() as u64;
        self.copy_out(header.note, &portion.note)?;
        header.note_length = portion.note.len() as u64;
        header.handle_count = portion.capabilities.len() as u64;
        let mut target = header.handles;
        for capability in portion.capabilities.drain(..) {
            let number = self.insert(capability)?;
            self.write(target, &number.to_le_bytes())?;
            target += 8;
        }
        self.write(address, &header.to_bytes())?;
        Ok(whole as u64)
    }

    fn peek_record(
        &self,
        taker: &Taker,
        address: u64,
        mut header: RecordHeader,
        length: usize,
    ) -> Result<u64, CallError> {
        let mut data = Vec::new();
        data.try_reserve_exact(length)
            .map_err(|_| CallError::Memory)?;
        let whole = taker.peek(|record| {
            let rest = record.rest();
            data.extend_from_slice(&rest[..rest.len().min(length)]);
            header.note_length = record.note.len() as u64;
            header.handle_count = record.capabilities.len() as u64;
            rest.len() as u64
        });
        let whole = match whole {
            Taken::Value(whole) => whole,
            Taken::Empty => return Err(CallError::Busy),
            Taken::Closed => return Err(CallError::Closed),
        };
        self.copy_out(header.data, &data)?;
        header.length = data.len() as u64;
        self.write(address, &header.to_bytes())?;
        Ok(whole)
    }

    fn create_pages(&self) -> Result<u64, CallError> {
        if self.handles.lock().available() == 0 {
            return Err(CallError::Limit);
        }
        let charge = self.account.charge().ok_or(CallError::Limit)?;
        let budget = self.space.lock().budget().ok_or(CallError::Memory)?;
        self.add_object(Object::Pages(SharedPages::new(budget, charge)))
    }

    fn place_pages(&self, address: u64) -> Result<u64, CallError> {
        let mut bytes = [0; PagesHeader::SIZE];
        self.read(address, &mut bytes)?;
        let header = PagesHeader::from_bytes(&bytes);
        let access = PlacedAccess::decode(header.access).ok_or(CallError::Argument)?;
        let (pages, can_write) = {
            let handles = self.handles.lock();
            let capability = handles.get(header.handle)?;
            let Object::Pages(pages) = capability.check(Rights::READ)? else {
                return Err(CallError::Handle);
            };
            (
                Arc::clone(pages),
                capability.rights().contains(Rights::WRITE),
            )
        };
        if access.write && !can_write {
            return Err(CallError::Rights);
        }
        let end = header.address.checked_add(header.length);
        let range = header.address..end.ok_or(CallError::Address)?;
        let mut space = self.space.lock();
        let result = space.place_pages(&pages, header.first, range, access, can_write);
        drop(space);
        result.map(|()| 0).map_err(|error| match error {
            MemoryError::OutOfFrames => CallError::Memory,
            _ => CallError::Address,
        })
    }

    fn seal_pages(&self, handle: u64) -> Result<u64, CallError> {
        let pages = {
            let handles = self.handles.lock();
            match handles.get(handle)?.check(Rights::WRITE)? {
                Object::Pages(pages) => Arc::clone(pages),
                _ => return Err(CallError::Handle),
            }
        };
        pages.seal().then_some(0).ok_or(CallError::Busy)
    }

    /// Copia un programma nel kernel, così che chi lo ha creato non possa più cambiarlo.
    fn create_program(&self, address: u64, length: u64) -> Result<u64, CallError> {
        const STEP: usize = 64 * 1024;
        let length = usize::try_from(length)
            .ok()
            .filter(|length| (1..=MAX_PROGRAM).contains(length))
            .ok_or(CallError::Size)?;
        if self.handles.lock().available() == 0 {
            return Err(CallError::Limit);
        }
        let charge = self.account.charge().ok_or(CallError::Limit)?;
        let pages = self
            .space
            .lock()
            .reserve(length.div_ceil(PAGE_SIZE as usize));
        let pages = pages.ok_or(CallError::Memory)?;
        let content = ContentCharge::take(length).ok_or(CallError::Memory)?;
        let mut file = Vec::new();
        file.try_reserve_exact(length)
            .map_err(|_| CallError::Memory)?;
        file.resize(length, 0);
        // A parti, per non tenere a lungo il blocco della memoria.
        for (index, part) in file.chunks_mut(STEP).enumerate() {
            let start = address.checked_add((index * STEP) as u64);
            self.read(start.ok_or(CallError::Address)?, part)?;
        }
        Program::parse(&file).map_err(|_| CallError::Program)?;
        self.add_object(Object::Program(object::Program::new(
            file, charge, content, pages,
        )))
    }

    fn read_header(&self, address: u64) -> Result<MessageHeader, CallError> {
        let mut bytes = [0; MessageHeader::SIZE];
        self.read(address, &mut bytes)?;
        let header = MessageHeader::from_bytes(&bytes);
        if header.version != MESSAGE_VERSION {
            return Err(CallError::Version);
        }
        Ok(header)
    }

    fn send(&self, handle: u64, address: u64, nanoseconds: u64) -> Result<u64, CallError> {
        let header = self.read_header(address)?;
        let length = usize::try_from(header.length).map_err(|_| CallError::Size)?;
        let handles = header
            .handles
            .get(..header.handle_count as usize)
            .ok_or(CallError::Size)?;
        if length > MAX_DATA {
            return Err(CallError::Size);
        }
        let endpoint = self.endpoint(handle, Rights::SEND)?;

        let check_room = || {
            if let Err(error) = self.endpoint(handle, Rights::SEND) {
                return Some(Err(error));
            }
            match endpoint.has_room() {
                Ok(true) => Some(Ok(())),
                Ok(false) => None,
                Err(error) => Some(Err(error.into())),
            }
        };
        let mut end = None;
        let mut wait_for_room = || {
            // Di norma c'è già posto, e l'orologio non serve.
            if let Some(result) = check_room() {
                return result;
            }
            let left = match (nanoseconds, end) {
                (FOREVER, _) => FOREVER,
                (_, Some(end)) => u64::saturating_sub(end, time::now_nanos()),
                (_, None) => {
                    end = Some(time::now_nanos().saturating_add(nanoseconds));
                    nanoseconds
                }
            };
            wait(&[endpoint.waiters()], left, check_room)
        };

        // La memoria si riserva solo quando c'è posto nella coda.
        wait_for_room()?;

        let mut message =
            Message::new(self.id, header.protocol, header.kind, length).ok_or(CallError::Memory)?;
        self.read(header.data, message.data_mut())?;
        self.take_capabilities(handle, handles, &mut message)?;
        loop {
            let Err((error, returned)) = endpoint.send(message) else {
                return Ok(0);
            };
            message = returned;
            let error = match error {
                // Un altro thread ha preso il posto.
                SendError::Full => match wait_for_room() {
                    Ok(()) => continue,
                    Err(error) => error,
                },
                SendError::Closed => CallError::Closed,
                SendError::Cycle => CallError::Argument,
            };
            // Gli handle tornano a chi li ha inviati, ma con un altro numero: lo scrive
            // nell'intestazione. I posti sono quelli appena liberati.
            self.give_back(address, header, &mut message);
            return Err(error);
        }
    }

    /// Sposta nel messaggio le capability indicate, tutte o nessuna.
    fn take_capabilities(
        &self,
        channel: u64,
        handles: &[u64],
        message: &mut Message,
    ) -> Result<(), CallError> {
        let mut table = self.handles.lock();
        for (index, handle) in handles.iter().enumerate() {
            if *handle == channel || handles[..index].contains(handle) {
                return Err(CallError::Argument);
            }
            table.get(*handle)?.check(Rights::TRANSFER)?;
        }
        for handle in handles {
            message.capabilities.push(table.remove(*handle)?);
        }
        Ok(())
    }

    fn give_back(&self, address: u64, mut header: MessageHeader, message: &mut Message) {
        for (handle, capability) in header
            .handles
            .iter_mut()
            .zip(message.capabilities.drain(..))
        {
            *handle = self.insert(capability).unwrap_or(0);
        }
        // Se l'intestazione non è scrivibile, il programma perde quegli handle.
        let _ = self.write(address, &header.to_bytes());
    }

    fn receive(&self, handle: u64, address: u64, nanoseconds: u64) -> Result<u64, CallError> {
        let mut header = self.read_header(address)?;
        self.check_writable(address, MessageHeader::SIZE)?;
        let length = usize::try_from(header.length).map_or(MAX_DATA, |length| length.min(MAX_DATA));
        let count = (header.handle_count as usize).min(MAX_HANDLES);
        self.check_writable(header.data, length)?;
        let endpoint = self.endpoint(handle, Rights::RECEIVE)?;

        let received = wait(&[endpoint.waiters()], nanoseconds, || {
            if let Err(error) = self.endpoint(handle, Rights::RECEIVE) {
                return Some(Err(error));
            }
            let available = self.handles.lock().available();
            match endpoint.receive(length, count.min(available)) {
                Received::Empty => None,
                Received::Closed => Some(Err(CallError::Closed)),
                Received::TooLarge(_, needed) if (available + 1..=count).contains(&needed) => {
                    Some(Err(CallError::Limit))
                }
                other => Some(Ok(other)),
            }
        })?;
        let mut message = match received {
            Received::Message(message) => message,
            Received::TooLarge(length, count) => {
                header.length = length as u64;
                header.handle_count = count as u32;
                self.write(address, &header.to_bytes())?;
                return Err(CallError::Size);
            }
            // Gestiti sopra.
            Received::Empty | Received::Closed => return Err(CallError::Closed),
        };

        header.length = message.data().len() as u64;
        header.handle_count = message.capabilities.len() as u32;
        header.protocol = message.protocol;
        header.kind = message.kind;
        header.sender = message.sender;
        header.handles = [0; MAX_HANDLES];
        for (target, capability) in header
            .handles
            .iter_mut()
            .zip(message.capabilities.drain(..))
        {
            *target = self.insert(capability)?;
        }
        self.write(header.data, message.data())?;
        self.write(address, &header.to_bytes())?;
        Ok(0)
    }
}

impl From<queue::SendError> for CallError {
    fn from(error: queue::SendError) -> Self {
        match error {
            queue::SendError::Closed => Self::Closed,
            queue::SendError::Full => Self::Busy,
        }
    }
}

impl From<SendError> for CallError {
    fn from(error: SendError) -> Self {
        match error {
            SendError::Closed => Self::Closed,
            SendError::Cycle => Self::Argument,
            SendError::Full => Self::Busy,
        }
    }
}
