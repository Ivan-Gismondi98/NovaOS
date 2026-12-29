use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("cp", nova_commands::cp)
}
