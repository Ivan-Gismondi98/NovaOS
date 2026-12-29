use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("mv", nova_commands::mv)
}
