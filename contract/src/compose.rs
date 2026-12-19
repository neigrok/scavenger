use std::process::Command;

use crate::errors::ContractError;

// the contract's own broker, as compose runs it: started for the run, restarted once in it, removed after it
pub struct Compose {
    file: String,
}

impl Compose {
    pub fn new(file: String) -> Self {
        Self { file }
    }

    pub fn up(&self) -> Result<(), ContractError> {
        self.run("start the contract's broker", &["up", "--detach", "--wait"])
    }

    pub fn restart_broker(&self, step: &str) -> Result<(), ContractError> {
        self.run(step, &["restart", "broker"])
    }

    // with all it kept, so every run starts from nothing
    pub fn down(&self) -> Result<(), ContractError> {
        self.run("remove the contract's broker", &["down", "--volumes"])
    }

    fn run(&self, step: &str, args: &[&str]) -> Result<(), ContractError> {
        let refused = |reason: String| ContractError::Command {
            step: step.to_string(),
            command: format!("docker compose -f {} {}", self.file, args.join(" ")),
            reason,
        };

        let output = Command::new("docker")
            .args(["compose", "-f", &self.file])
            .args(args)
            .output()
            .map_err(|error| refused(format!("can't run: {error}")))?;
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            return Err(refused(format!(
                "failed with {}: {}",
                output.status,
                said.trim()
            )));
        }

        Ok(())
    }
}
