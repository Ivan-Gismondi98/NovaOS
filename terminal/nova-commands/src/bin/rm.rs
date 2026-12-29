use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("rm", nova_commands::rm)
}
