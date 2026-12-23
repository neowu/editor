mod shell_builder;
pub mod shell_env;
mod shell_kind;

pub use shell_builder::ShellBuilder;
pub use shell_env::set_pre_exec_to_start_new_session;
pub use shell_kind::Shell;
pub use shell_kind::ShellKind;
pub use shell_kind::get_system_shell;
