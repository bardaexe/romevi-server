use crate::Runtime;
use mlua::MultiValue;

impl Runtime {
    pub fn command(&mut self, source: u64, raw: &str, authorized: bool) -> mlua::Result<()> {
        if raw.len() > 4096 {
            return Err(mlua::Error::runtime("command length limit"));
        }
        let mut words = raw.split_whitespace();
        let name = words.next().unwrap_or_default().trim_start_matches('/');
        let args: Vec<_> = words.collect();
        for resource in self.resources.values() {
            let command = resource
                .state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?
                .commands
                .get(name)
                .cloned();
            if let Some((function, restricted)) = command {
                if restricted && source != 0 && !authorized {
                    return Err(mlua::Error::runtime("restricted command"));
                }
                let lua = &resource.vm.lua;
                lua.globals().set("source", source)?;
                let thread = lua.create_thread(function)?;
                let result = resource.vm.resume(
                    &thread,
                    MultiValue::from_vec(vec![
                        mlua::Value::Integer(i64::try_from(source).map_err(mlua::Error::external)?),
                        mlua::Value::Table(lua.create_sequence_from(args)?),
                        mlua::Value::String(lua.create_string(raw)?),
                    ]),
                );
                lua.globals().set("source", 0)?;
                result?;
                if thread.status() == mlua::ThreadStatus::Resumable {
                    return Err(mlua::Error::runtime(
                        "commands must schedule Wait in CreateThread",
                    ));
                }
                return Ok(());
            }
        }
        Err(mlua::Error::runtime("unknown command"))
    }
}
