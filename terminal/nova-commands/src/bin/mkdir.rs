use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("mkdir", nova_commands::mkdir)
}
