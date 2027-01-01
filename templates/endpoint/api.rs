use serde_json::Value;

// The generated contract selects one variant per workspace.
#[allow(dead_code)]
enum Auth {
    None,
    Cookie(&'static str),
    Bearer,
}

pub fn needs_credentials() -> bool {
    !matches!(AUTH, Auth::None)
}

pub struct View {
    pub name: &'static str,
    pub compact: bool,
    pointer: &'static str,
    decode: fn(&Value) -> Result<Value, Error>,
}

fn decode<T: DeserializeOwned + serde::Serialize>(row: &Value) -> Result<Value, Error> {
    let typed = T::deserialize(row).map_err(|_| Error::Schema)?;
    let output=serde_json::to_value(typed).map_err(|_| Error::Schema)?;
    // Serde also accepts positional arrays for structs. Enforce named wire fields
    // so a changed response cannot silently assign values to the wrong fields.
    if !matches_projection(row,&output){return Err(Error::Schema)}
    Ok(output)
}

fn matches_projection(raw:&Value, selected:&Value)->bool{
    match selected {
        Value::Object(fields)=>raw.is_object() && fields.iter().all(|(k,v)|raw.get(k).is_some_and(|input| matches_projection(input,v))),
        Value::Array(rows)=>raw.as_array().is_some_and(|a|a.len()==rows.len() && a.iter().zip(rows).all(|(input,v)|matches_projection(input,v))),
        _=>true,
    }
}

// Never expose the whole response or derive Debug on it.
pub struct Response(Value);
impl Response {
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_BODY {
            return Err(Error::TooLarge);
        }
        serde_json::from_slice(bytes).map(Self).map_err(|_| Error::Schema)
    }
    pub fn project(&self, view: &View) -> Result<Value, Error> {
        (view.decode)(self.0.pointer(view.pointer).ok_or(Error::Schema)?)
    }
}

impl Client {
    pub async fn read(&self, secret: Option<&SecretString>) -> Result<Response, Error> {
        let url=self.origin.join(ROUTE).map_err(|_| Error::Input)?;
        let mut request=self.http.get(url).header(header::ACCEPT,"application/json");
        let pair=match (&AUTH,secret) {
            (Auth::None,None)=>None,
            (Auth::Bearer,Some(s)) if valid_secret(s)=>Some((header::AUTHORIZATION,format!("Bearer {}",s.expose_secret()))),
            (Auth::Cookie(name),Some(s)) if valid_secret(s) && !s.expose_secret().contains([';',',','"','\\'])=>{
                Some((header::COOKIE,format!("{name}={}",s.expose_secret())))
            }
            _=>return Err(Error::Input),
        };
        if let Some((key,text))=pair {
            let mut value=header::HeaderValue::from_str(&text).map_err(|_|Error::Input)?;
            value.set_sensitive(true);
            request=request.header(key,value);
        }
        Self::send_json(request).await.map(Response)
    }
}

fn valid_secret(s:&SecretString)->bool{
    let raw=s.expose_secret();
    (1..=8192).contains(&raw.len()) && raw.bytes().all(|b|b.is_ascii_graphic())
}

#[cfg(test)]
mod endpoint_tests {
    use super::*;
    use wiremock::{Mock,MockServer,ResponseTemplate,matchers::{method,path}};
    #[tokio::test]
    async fn fixed_get_uses_only_declared_auth(){
        let server=MockServer::start().await;
        Mock::given(method("GET")).and(path(ROUTE))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
            .expect(1).mount(&server).await;
        let client=Client::build(&server.uri()).unwrap();
        let secret=SecretString::from("synthetic");
        if needs_credentials(){
            assert!(matches!(client.read(None).await,Err(Error::Input)));
        }
        let _response=client.read(needs_credentials().then_some(&secret)).await.unwrap();
        let requests=server.received_requests().await.unwrap();
        assert_eq!(requests.len(),1);
        let headers=&requests[0].headers;
        assert!(requests[0].url.query().is_none());
        match AUTH{
            Auth::None=>assert!(!headers.contains_key("authorization") && !headers.contains_key("cookie")),
            Auth::Bearer=>{
                assert_eq!(headers["authorization"],"Bearer synthetic");
                assert!(!headers.contains_key("cookie"));
            }
            Auth::Cookie(name)=>{
                assert_eq!(headers["cookie"].to_str().unwrap(),format!("{name}=synthetic"));
                assert!(!headers.contains_key("authorization"));
            }
        }
    }
}
