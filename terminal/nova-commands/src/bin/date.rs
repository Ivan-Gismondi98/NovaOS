use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("date", nova_commands::date)
}
