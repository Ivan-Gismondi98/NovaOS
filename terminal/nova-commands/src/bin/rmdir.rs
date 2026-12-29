use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("rmdir", nova_commands::rmdir)
}
