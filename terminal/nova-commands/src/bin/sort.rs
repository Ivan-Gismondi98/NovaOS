use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("sort", nova_commands::sort)
}
