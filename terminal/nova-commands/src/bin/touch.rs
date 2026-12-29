use std::process::ExitCode;

fn main() -> ExitCode {
    nova_commands::run("touch", nova_commands::touch)
}
