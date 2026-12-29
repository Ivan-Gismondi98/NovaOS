use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("head", nova_commands::head)
}
