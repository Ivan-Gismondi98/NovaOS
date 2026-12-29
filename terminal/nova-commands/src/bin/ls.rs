use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("ls", nova_commands::ls)
}
