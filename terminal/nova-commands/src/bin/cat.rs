use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("cat", nova_commands::cat)
}
