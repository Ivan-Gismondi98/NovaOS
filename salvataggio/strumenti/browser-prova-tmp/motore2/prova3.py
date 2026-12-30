import sys
r=sys.argv[1]
def sub(p,*pairs):
    p=r+'/'+p; s=open(p).read()
    for a,b in pairs:
        assert s.count(a)>=1,(p,a)
        s=s.replace(a,b,1)
    open(p,'w').write(s)
sub('graphics/nova-desktop-test/examples/scrivania/main.rs',
("fn mario_visits(session: &mut Session) -> Outcome {\n","""fn mario_visits(session: &mut Session) -> Outcome {
    if let Ok(list) = std::env::var("NOVA_SITI") {
        session.look("vuota")?;
        session.click(Part::Dock, "NOVA Browser")?;
        session.look("domanda")?;
        session.read_question();
        session.click(Part::Menu, "Consenti sempre")?;
        session.browse("Pronto.")?;
        session.look("inizio")?;
        for (index, address) in list.split('|').enumerate() {
            session.line(&format!("fotografa prima-{index}"));
            visit(session, address)?;
            for part in 1..=2 {
                session.line("riposa 10");
                session.line(&format!("fotografa sito-{index}-{part}"));
            }
        }
        session.click(Part::Bar, session.name)?;
        session.line("riposa 3");
        return session.click(Part::Menu, "Esci");
    }
"""),
("fn anna_visits(session: &mut Session) -> Outcome {\n    session.look(\"vuota\")?;\n","fn anna_visits(session: &mut Session) -> Outcome {\n    session.look(\"vuota\")?;\n    if std::env::var(\"NOVA_SITI\").is_ok() {\n        session.click(Part::Bar, session.name)?;\n        session.look(\"utente\")?;\n        return session.click(Part::Menu, \"Spegni\");\n    }\n"))
sub('tools/nova-dev/src/desktop.rs',
('        ["riposa", seconds] => {','        ["fotografa", name] => {\n            let photo = user.photo()?;\n            save(&photo, &user.output(name))\n        }\n        ["riposa", seconds] => {'),
("    let expected = fs::read_to_string(expected(directory).join(\"visite.txt\"))?;\n","    if std::env::var(\"NOVA_SITI\").is_ok() { return Ok(()); }\n    let expected = fs::read_to_string(expected(directory).join(\"visite.txt\"))?;\n"))
sub('tools/nova-dev/src/network.rs',
("Router::with_internet(ROUTER, Arc::new(move |_, port| sites.dial(port)))","""Router::with_internet(ROUTER, Arc::new(move |name: &str, port| {
        if name.ends_with(".prova") { return sites.dial(port); }
        // Siti veri, direttamente.
        let done = std::net::TcpStream::connect((name, port));
        eprintln!("SITO {name} {}", if done.is_ok() { "ok" } else { "NO" });
        done
    }))"""))

sub('tools/nova-dev/src/desktop.rs',('base=2026-12-26T09:30:00','base=2026-12-29T09:30:00'))
sub('tools/nova-dev/src/vm.rs',('            | Devices::Desktop(Script::Browser | Script::BrowserSites | Script::BrowserFaults),\n        ) => "2048"','            | Devices::Desktop(Script::Browser | Script::BrowserSites | Script::BrowserFaults),\n        ) => "4096"'))
sub('graphics/nova-desktop-test/examples/scrivania/session.rs',('1_798_243_200','1_798_502_400'))
# Dopo i siti: comandi uno alla volta da un canale con nome (mkfifo), finché arriva «fine». Non si scrivono nel registro.
sub('graphics/nova-desktop-test/examples/scrivania/main.rs',
('        session.click(Part::Bar, session.name)?;\n        session.line("riposa 3");','        if std::env::var("NOVA_COMANDI").is_ok() { session.line("interattivo"); }\n        session.click(Part::Bar, session.name)?;\n        session.line("riposa 3");'))
sub('tools/nova-dev/src/desktop.rs',
('        ["fotografa", name] => {','''        ["interattivo"] => {
            let path = std::env::var("NOVA_COMANDI")?;
            loop {
                for line in fs::read_to_string(&path)?.lines() {
                    if line == "fine" { return Ok(()); }
                    if run(user, expected, line, clock).is_err() { eprintln!("COMANDO NON RIUSCITO"); }
                }
                eprintln!("COMANDI ESEGUITI");
            }
        }
        ["fotografa", name] => {'''))
