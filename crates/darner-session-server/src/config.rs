//! Deliberately supported server.cfg directives; never executes a shell or Lua.
use std::{net::SocketAddr,path::{Path,PathBuf}};
use anyhow::{Context,bail};
use darner_session::{Mode,resource};
#[derive(Debug,Default)]
pub struct Settings {
    pub launcher_files:Option<PathBuf>,pub game_files:Option<PathBuf>,pub master_directory:bool,
    pub directory:Option<SocketAddr>,pub public_port:Option<u16>,pub story_hosts:Vec<u64>,pub identity_broker:Option<SocketAddr>,pub identity_broker_key:Option<String>,
    pub hostname:Option<String>,pub listen:Option<SocketAddr>,pub udp:Option<SocketAddr>,pub mode:Option<Mode>,pub capacity:Option<usize>,
    pub resources:Option<PathBuf>,pub starts:Vec<String>,pub accounts:Option<PathBuf>,pub script_database:Option<PathBuf>,
    pub world_database:Option<PathBuf>,pub world_population:Option<PathBuf>,pub world_weather:Option<u32>,pub voice_radius:Option<f32>,pub require_launcher:bool,
}
impl Settings {
    /// Create starter files without ever replacing an owner's configuration.
    pub fn initialize(directory:&Path)->anyhow::Result<Vec<PathBuf>>{
        use std::io::Write;
        std::fs::create_dir_all(directory)?;let mut written=Vec::new();
        for (name,text) in [("server.cfg",include_str!("../../../server.cfg.example")),("permissions.cfg",include_str!("../../../permissions.cfg.example"))]{
            let path=directory.join(name);
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path){
                Ok(mut file)=>{file.write_all(text.as_bytes())?;written.push(path);},
                Err(error) if error.kind()==std::io::ErrorKind::AlreadyExists=>{},
                Err(error)=>return Err(error.into()),
            }
        }
        Ok(written)
    }
    pub fn load(path:&Path)->anyhow::Result<Self>{
        let path=path.canonicalize().context("server.cfg")?;
        let root=path.parent().context("server.cfg directory")?;
        let mut settings=Self::default();settings.file(root,&path,&mut Vec::new())?;
        if !settings.starts.is_empty()&&settings.resources.is_none(){settings.resources=Some(root.join("resources"));}
        Ok(settings)
    }
    fn file(&mut self,root:&Path,path:&Path,stack:&mut Vec<PathBuf>)->anyhow::Result<()>{
        let path=path.canonicalize().context("included config file")?;
        if !path.starts_with(root)||stack.len()>=8||stack.contains(&path){bail!("config include escapes its directory, cycles or exceeds depth 8");}
        if std::fs::metadata(&path)?.len()>65536{bail!("config file exceeds 64 KiB");}
        stack.push(path.clone());
        let text=std::fs::read_to_string(&path)?;
        for (index,line) in text.lines().enumerate(){
            let args=words(line).with_context(||format!("{}:{}",path.display(),index+1))?;
            if args.is_empty(){continue;}
            self.directive(root,&args,stack).with_context(||format!("{}:{} directive {}",path.display(),index+1,args[0]))?;
        }
        stack.pop();Ok(())
    }
    fn directive(&mut self,root:&Path,args:&[String],stack:&mut Vec<PathBuf>)->anyhow::Result<()>{
        let [command,tail @ ..]=args else{return Ok(());};
        match command.as_str(){
            "exec"=>{let [file]=tail else{bail!("exec requires one relative file");};self.file(root,&root.join(file),stack)?;},
            "ensure"|"start"=>{
                let [name]=tail else{bail!("ensure requires one resource name");};resource::validate_name(name)?;
                if !self.starts.contains(name){if self.starts.len()>=resource::MAX_RESOURCES{bail!("resource limit exceeded");}self.starts.push(name.clone());}
            },
            "endpoint_add_tcp"=>{let [value]=tail else{bail!("one TCP endpoint supported");};if self.listen.is_some(){bail!("multiple TCP endpoints are not supported");}self.listen=Some(value.parse().context("invalid TCP endpoint")?);},
            "sv_hostname"=>{let [value]=tail else{bail!("sv_hostname requires one quoted name");};if value.is_empty()||value.chars().count()>64||value.chars().any(char::is_control){bail!("invalid server name");}self.hostname=Some(value.clone());},
            "sv_maxclients"=>{let [value]=tail else{bail!("sv_maxclients requires a number");};let n=value.parse().context("invalid capacity")?;if !(2..=darner_session::MAX_PLAYERS).contains(&n){bail!("capacity must be 2 to 8");}self.capacity=Some(n);},
            "set"=>{
                let [key,value]=tail else{bail!("set requires a key and one quoted value");};
                match key.as_str(){
                    "launcher_files"=>self.launcher_files=Some(root.join(value)),
                    "game_files"=>self.game_files=Some(root.join(value)),
                    "master_directory"=>self.master_directory=match value.as_str(){"true"|"1"=>true,"false"|"0"=>false,_=>bail!("master_directory must be true or false")},
                    "identity_broker"=>self.identity_broker=Some(value.parse().context("invalid identity broker endpoint")?),
                    "identity_broker_key"=>{if value.len()!=64||!value.bytes().all(|byte|byte.is_ascii_hexdigit()){bail!("invalid identity broker public key");}self.identity_broker_key=Some(value.clone());},
                    "directory_endpoint"=>self.directory=Some(value.parse().context("invalid directory endpoint")?),
                    "public_game_port"=>{let port:u16=value.parse().context("invalid public game port")?;if port<1024{bail!("public game port must be 1024 or higher");}self.public_port=Some(port);},
                    "story_host_profiles"=>{self.story_hosts=if value.is_empty(){Vec::new()}else{value.split(',').map(|id|id.trim().parse::<u64>().context("invalid host profile id")).collect::<anyhow::Result<Vec<_>>>()?};if self.story_hosts.len()>64||self.story_hosts.contains(&0){bail!("invalid Story host profile list");}},
                    "game_mode"=>self.mode=Some(value.parse()?),
                    "resources_path"=>self.resources=Some(root.join(value)),
                    "accounts_database"=>self.accounts=Some(root.join(value)),
                    "script_database"=>self.script_database=Some(root.join(value)),
                    "world_database"=>self.world_database=Some(root.join(value)),
                    "world_population"=>self.world_population=Some(root.join(value)),
                    "world_weather"=>self.world_weather=Some(value.parse().context("invalid weather hash")?),
                    "voice_radius"=>{let radius:f32=value.parse().context("invalid voice radius")?;if !radius.is_finite()||!(1.0..=100.0).contains(&radius){bail!("voice radius must be 1 to 100 metres");}self.voice_radius=Some(radius);},
                    "require_launcher"=>self.require_launcher=match value.as_str(){"true"|"1"=>true,"false"|"0"=>false,_=>bail!("require_launcher must be true or false")},
                    _=>bail!("unsupported setting; see server.cfg.example (values are not logged)"),
                }
            },
            "endpoint_add_udp"=>{let [value]=tail else{bail!("one UDP endpoint supported");};if self.udp.is_some(){bail!("multiple UDP endpoints are not supported");}self.udp=Some(value.parse().context("invalid UDP endpoint")?);},
            _=>bail!("unsupported directive; see server.cfg.example"),
        }
        Ok(())
    }
}
fn words(line:&str)->anyhow::Result<Vec<String>>{
    let mut result=Vec::new();let mut word=String::new();let mut quoted=None;let mut started=false;let mut chars=line.chars().peekable();
    while let Some(ch)=chars.next(){
        if let Some(quote)=quoted {
            if ch==quote{quoted=None;}else if ch=='\\'&&chars.peek().is_some_and(|next|*next==quote||*next=='\\'){if let Some(next)=chars.next(){word.push(next);}}else{word.push(ch);}
            continue;
        }
        if ch=='#'||(ch=='/'&&chars.peek()==Some(&'/')){break;}
        if ch=='"'||ch=='\''{quoted=Some(ch);started=true;}
        else if ch.is_whitespace(){if started{result.push(std::mem::take(&mut word));started=false;}}
        else if ch==';'{bail!("use one directive per line");}
        else{word.push(ch);started=true;}
    }
    if quoted.is_some(){bail!("unterminated quoted value");}
    if started{result.push(word);}Ok(result)
}
#[cfg(test)]mod tests {
    use super::*;
    #[test]fn quoted_names_comments_and_windows_paths_are_preserved(){assert_eq!(words("sv_hostname \"Leonida #1 // RP\" # comment").unwrap(),["sv_hostname","Leonida #1 // RP"]);assert_eq!(words("set resources_path \"D:\\Server\\resources\"").unwrap()[2],"D:\\Server\\resources");assert!(words("ensure core; ensure other").is_err());}
    #[test]fn cfg_resource_order_is_deduplicated_and_unknown_directives_fail(){let mut settings=Settings::default();let root=Path::new(".");let mut stack=Vec::new();for name in ["base","es_extended","base"]{settings.directive(root,&["ensure".into(),name.into()],&mut stack).unwrap();}assert_eq!(settings.starts,["base","es_extended"]);assert!(settings.directive(root,&["set".into(),"mysql_connection_string".into(),"secret".into()],&mut stack).is_err());settings.directive(root,&["endpoint_add_udp".into(),"0.0.0.0:46060".into()],&mut stack).unwrap();assert_eq!(settings.udp,Some("0.0.0.0:46060".parse().unwrap()));}
    #[test]fn initialization_preserves_owner_files_and_include_cycles_fail(){
        let mut random=[0;8];getrandom::fill(&mut random).unwrap();let root=std::env::temp_dir().join(format!("leonida-cfg-{}",u64::from_le_bytes(random)));
        assert_eq!(Settings::initialize(&root).unwrap().len(),2);
        std::fs::write(root.join("server.cfg"),"sv_hostname \"Owner's server\"\nexec permissions.cfg\nensure dar_core\n").unwrap();
        assert!(Settings::initialize(&root).unwrap().is_empty());let settings=Settings::load(&root.join("server.cfg")).unwrap();assert_eq!(settings.hostname.as_deref(),Some("Owner's server"));assert_eq!(settings.starts,["dar_core"]);
        std::fs::write(root.join("permissions.cfg"),"exec server.cfg\n").unwrap();assert!(Settings::load(&root.join("server.cfg")).is_err());std::fs::remove_dir_all(root).unwrap();
    }
}
