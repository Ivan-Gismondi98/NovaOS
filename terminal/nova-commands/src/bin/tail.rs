use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("tail", nova_commands::tail)
}
