use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("sleep", nova_commands::sleep)
}
