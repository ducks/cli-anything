mod credentials;
mod output;
use __CRATE___api::{self as api,Response,VIEWS};
use clap::{Arg,ArgAction,Command};
use secrecy::SecretString;
use std::{collections::BTreeMap,io::{IsTerminal,Read},process::ExitCode};

const CREDENTIAL_ATTRS: &[&str]=&[__CREDENTIAL_ATTRS__];

fn cli()->Command {
    let mut cli=Command::new("__PROJECT__-cli")
        .version(env!("CARGO_PKG_VERSION")).subcommand_required(true)
        .arg(Arg::new("json").long("json").global(true).action(ArgAction::SetTrue).help("Emit a versioned JSON envelope"))
        .subcommand(Command::new("info").about("Show local endpoint metadata"));
    if api::needs_credentials(){
        cli=cli.subcommand(Command::new("credentials").subcommand_required(true)
            .subcommand(Command::new("set")).subcommand(Command::new("clear")));
    }
    let leaf=|name:&'static str|Command::new(name).arg(Arg::new("input").long("input")
        .value_parser(clap::value_parser!(std::path::PathBuf)).value_name("FILE")
        .help("Project a local JSON response without network or keyring access"));
    let mut groups=BTreeMap::new();
    for view in VIEWS {
        if let Some((group,sub))=view.name.split_once(' '){
            groups.entry(group).or_insert_with(Vec::new).push(leaf(sub));
        }else{
            cli=cli.subcommand(leaf(view.name));
        }
    }
    for (name,commands) in groups{
        cli=cli.subcommand(Command::new(name).subcommand_required(true).subcommands(commands));
    }
    cli
}

fn render(data:&serde_json::Value,compact:bool)->Result<(),String>{
    use std::io::Write;
    let mut out=std::io::stdout().lock();
    let rows=data.as_array().map(Vec::as_slice).unwrap_or_else(||std::slice::from_ref(data));
    if rows.is_empty(){return writeln!(out,"No rows").map_err(|_|"Cannot write output".into())}
    for (i,row) in rows.iter().enumerate(){
        let object=row.as_object().ok_or("Unexpected output shape")?;
        let fields=object.iter().map(|(key,v)|{
            let text=if let Some(s)=v.as_str(){output::terminal(s)}else{v.to_string()};
            if compact {format!("{key}={text}")}else{format!("{key}  {text}")}
        }).collect::<Vec<_>>();
        let separator=if compact{"  "}else{"\n"};
        let gap=if i>0 && !compact{"\n"}else{""};
        writeln!(out,"{gap}{}",fields.join(separator)).map_err(|_|"Cannot write output")?;
    }
    Ok(())
}

async fn run()->Result<(),String>{
    let args=cli().get_matches();
    let (name,sub)=args.subcommand().ok_or("Missing command")?;
    let json=args.get_flag("json");
    match name {
        "info"=>{
            let info=serde_json::json!({"origin":api::API_ORIGIN,"commands":VIEWS.len(),"credentials_required":api::needs_credentials()});
            return if json{output::json("info",&info)}else{render(&info,false)};
        }
        "credentials"=>{
            if sub.subcommand_name()==Some("clear"){return credentials::clear()}
            if !std::io::stdin().is_terminal(){return Err("Credential entry requires an interactive terminal".into())}
            let secret=SecretString::from(rpassword::prompt_password("Credential (hidden): ").map_err(|_|"Cannot read credential")?);
            return credentials::store(&secret);
        }
        _=>{}
    }
    let (command,leaf)=match sub.subcommand(){
        Some((child,leaf))=>(format!("{name} {child}"),leaf),
        None=>(name.to_owned(),sub),
    };
    let view=VIEWS.iter().find(|v|v.name==command).ok_or("Unknown command")?;
    let response=if let Some(path)=leaf.get_one::<std::path::PathBuf>("input"){
        let mut bytes=Vec::new();
        std::fs::File::open(path).and_then(|f|f.take(1024*1024+1).read_to_end(&mut bytes)).map_err(|_|"Cannot read local response")?;
        Response::parse(&bytes)
    }else{
        let secret=api::needs_credentials().then(credentials::load).transpose()?;
        api::Client::new().map_err(|e|e.to_string())?.read(secret.as_ref()).await
    }.map_err(|e|e.to_string())?;
    let data=response.project(view).map_err(|e|e.to_string())?;
    if json{output::json(view.name,&data)}else{render(&data,view.compact)}
}
#[tokio::main(flavor="current_thread")]
async fn main()->ExitCode{
    match run().await {
        Ok(())=>ExitCode::SUCCESS,
        Err(message)=>{eprintln!("__PROJECT__-cli: {message}");ExitCode::FAILURE}
    }
}
