use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("wc", nova_commands::wc)
}
