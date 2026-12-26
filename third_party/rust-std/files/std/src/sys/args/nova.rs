pub use super::common::Args;
use crate::sys::pal::environment;

pub fn args() -> Args {
    Args::new(environment().arguments.clone())
}
