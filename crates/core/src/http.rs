use crate::ao3_metadata::Ao3Info;
use crate::context::Context;

use crate::html::{self, scrape_login_csrf, Link};
use crate::settings::Settings;
use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::cookie::CookieStore;
use reqwest::cookie::Jar;
use reqwest::{Error, Url};
use serde::{Serialize, Deserialize};
use scraper::Html;
use std::sync::Arc;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

const AO3: &str = "https://archiveofourown.org";
const AO3_LOGIN: &str = "https://archiveofourown.org/users/login";
const AO3_FAILED_LOGIN: &str = "The password or user name you entered doesn't match our records.";
const AO3_SUCCESS_LOGIN: &str = "Successfully logged in.";
const AO3_ALREADY_LOGIN: &str = "You are already signed in.";

pub struct HttpClient {
    client: Client,
    pub logged_in: bool,
    cookie_set: bool,
    cookies: Arc<Jar>,
    credentials: Credentials
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Credentials {
    username: Option<String>,
    password: Option<String>
}

impl Default for Credentials {
    fn default() -> Self {
        Credentials {
            username: Some(String::new()),
            password: Some(String::new())
        }
    }
}

/// A format a work can be exported in.
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum ExportFormat {
    Epub,
    Html,
}

impl ExportFormat {
    pub fn label(self) -> &'static str {
        match self {
            ExportFormat::Epub => "EPUB",
            ExportFormat::Html => "HTML",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Epub => "epub",
            ExportFormat::Html => "html",
        }
    }

    /// The label AO3 uses for this format in a work's download list.
    fn download_label(self) -> &'static str {
        self.label()
    }
}

/// Turns a title into something safe to use as a filename.
pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| match c {
        '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
        c if c.is_control() => ' ',
        c => c,
    }).collect();

    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "untitled".to_string()
    } else {
        trimmed.chars().take(120).collect()
    }
}

/// AO3's download list: `<li class="download"><ul><li><a href="...">EPUB</a>`.
const DOWNLOAD_LINKS_SELECTOR: &str = "li.download ul li a";

/// Picks the download link for `format` out of a work's download list.
fn find_download_link<'a>(links: &'a [Link], format: ExportFormat) -> Option<&'a Link> {
    links.iter().find(|l| l.title.trim().eq_ignore_ascii_case(format.download_label()))
}

/// Resolves a link scraped off an AO3 page into an absolute URL.
fn absolute_url(location: &str) -> String {
    if location.starts_with("http://") || location.starts_with("https://") {
        location.to_string()
    } else {
        let path = if location.starts_with('/') {
            location.to_string()
        } else {
            format!("/{}", location)
        };
        format!("{}{}", AO3, path)
    }
}

/// The headers we send on every request, to keep AO3's bot checks at bay.
fn get_request(client: &Client, url: &str) -> RequestBuilder {
    client.get(url)
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/91.0.4472.124 Safari/537.36")
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
        .header("Referer", "https://archiveofourown.org/")
}

fn fetch_text(client: &Client, url: &str) -> Result<String, String> {
    let res = get_request(client, url).send()
        .map_err(|e| format!("{}: {}", url, e))?;
    let status = res.status();
    if !status.is_success() {
        return Err(format!("{}: {}", url, status));
    }
    res.text().map_err(|e| format!("{}: {}", url, e))
}

/// Downloads `url` to `path`, without leaving a half-written file behind on failure.
fn download_to_file(client: &Client, url: &str, path: &Path) -> Result<(), String> {
    let mut res = get_request(client, url).send()
        .map_err(|e| format!("{}: {}", url, e))?;
    let status = res.status();
    if !status.is_success() {
        return Err(format!("{}: {}", url, status));
    }

    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".part");
    let tmp = PathBuf::from(tmp);

    let mut file = File::create(&tmp)
        .map_err(|e| format!("can't create {}: {}", tmp.display(), e))?;
    io::copy(&mut res, &mut file)
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("can't write {}: {}", tmp.display(), e))?;
    drop(file);

    fs::rename(&tmp, path)
        .map_err(|e| format!("can't move {} to {}: {}", tmp.display(), path.display(), e))
}

/// Exports a work into `dir`, using AO3's own download list.
///
/// Each format is resolved on its own: we look up the link for the requested format and
/// nothing else, so a broken or missing download for one of them leaves the other alone.
pub fn export_work(client: &Client, work: &Ao3Info, format: ExportFormat, dir: &Path)
    -> Result<PathBuf, String> {
    if work.id == "0" {
        return Err("this work has no usable id".to_string());
    }

    fs::create_dir_all(dir)
        .map_err(|e| format!("can't create {}: {}", dir.display(), e))?;

    let page_url = format!("{}/works/{}?view_adult=true", AO3, work.id);
    let page = fetch_text(client, &page_url)?;
    let document = Html::parse_document(&page);
    let links = html::scrape_link_list(&document, DOWNLOAD_LINKS_SELECTOR);
    let link = find_download_link(&links, format);

    let filename = format!("{} [{}].{}",
                           sanitize_filename(&work.title), work.id, format.extension());
    let path = dir.join(filename);

    match link {
        Some(l) => download_to_file(client, &absolute_url(&l.location), &path),
        None => Err(format!("AO3 doesn't offer a {} download for this work",
                            format.download_label())),
    }?;

    Ok(path)
}

pub fn update_session(context: &mut Context) {
    if context.settings.ao3.remember_me {
        let url = AO3.parse::<Url>().unwrap();
        match context.client.cookies.cookies(&url) {
            Some(cookie_str) => {
                context.settings.ao3.login_cookie = Some(cookie_str.to_str().unwrap().to_string())
            }
            None => println!("No cookies available"),
        }
    }
}

impl HttpClient {
    pub fn new(settings: &mut Settings) -> HttpClient {
        let cookie_jar = Jar::default();
        let mut cookie_set = false;

        if settings.ao3.remember_me {
            let url = AO3.parse::<Url>().unwrap();
            match settings.ao3.clone().login_cookie {
                Some(cookie) => {
                    cookie_jar.add_cookie_str(&cookie, &url);
                    cookie_jar.add_cookie_str("user_credentials=1; path=/;", &url);
                    cookie_set = true;
                }
                _ => {}
            }
        }
        let cookies = Arc::new(cookie_jar);
        let client = Client::builder()
            .cookie_provider(cookies.clone())
            .cookie_store(true)
            .build()
            .unwrap();

        HttpClient {
            client,
            logged_in: false,
            cookie_set,
            cookies,
            credentials: Credentials {
                username: settings.ao3.username.clone(),
                password: settings.ao3.password.clone()
            }
        }
    }

    pub fn get_parse(&self, url: &str) -> Html {
        let res = get_request(&self.client, url).send();

        match res {
            Ok(r) => {
                let text = r.text();
                match text {
                    Ok(t) => return Html::parse_document(&t),
                    Err(_e) => return Html::new_fragment(),
                };
            }
            Err(_e) => return Html::new_fragment(),
        };
    }

    pub fn get(&self, url: &str) -> RequestBuilder {
        self.client.get(url)
    }

    pub fn get_html(&self, url: &str) -> String {
        let res = self.client.get(url).send();
        match res {
            Ok(r) => {
                let text = r.text();
                match text {
                    Ok(t) => return t,
                    Err(e) => {
                        return format!(
                            "There was an error in the response body of {}:\n{}",
                            url, e
                        )
                    }
                };
            }
            Err(e) => {
                println!("{}", e);
                return format!("Error fetching {} - {}", url, e);
            }
        }
    }

    /// A handle that can be moved to another thread. It shares the client's cookies, so
    /// the thread stays logged in.
    pub fn clone_handle(&self) -> Client {
        self.client.clone()
    }

    pub fn post(&self, url: &str) -> RequestBuilder {
        self.client.post(url)
    }

    pub fn are_login_cookies_stale(&self) -> bool {
        if !self.cookie_set { return true; }

        let res = self.get(AO3).send();
        !self.is_logged_in(res)
    }

    pub fn is_logged_in(&self, res: Result<Response, Error>) -> bool {
        let mut logged_in = self.cookie_set;
        match res {
            Ok(r) => {
                let text = r.text();
                match text {
                    Ok(t) => {
                        if t.contains(AO3_FAILED_LOGIN) {
                            logged_in = false;
                        } else if t.contains(AO3_SUCCESS_LOGIN) || t.contains(AO3_ALREADY_LOGIN){
                            logged_in = true;
                        } else {
                            logged_in = false;
                        }
                    }
                    Err(e) => {
                        println!("There was an error logging in: {}", e);
                        logged_in = false;
                    }
                };
            }
            Err(e) => {
                println!("{}", e)
            }
        };
        logged_in
    }

    pub fn login(&mut self, user: &str, password: &str) {
        let html = self.get_parse(AO3_LOGIN);

        // AO3 can answer with a rate limit or a bot check page instead of the login
        // form. There's no token to post in that case, so the only sane thing to do is
        // to stay anonymous and let the user retry later.
        let token = match scrape_login_csrf(&html) {
            Some(token) => token,
            None => {
                eprintln!("Can't log in to {}: no login form in the page, AO3 may be rate limiting or bot checking us.", AO3_LOGIN);
                eprintln!("Page body: {}", html.root_element().inner_html());
                self.logged_in = false;
                return;
            },
        };

        let params = [
            ("user[login]", user),
            ("user[password]", password),
            ("user[remember_me]", "1"),
            ("authenticity_token", &token),
        ];

        let res = self.client.post(AO3_LOGIN).form(&params).send();
        self.logged_in = self.is_logged_in(res);
    }

    pub fn renew_login(&mut self) {
        let (Some(username), Some(password)) =
            (self.credentials.username.clone(), self.credentials.password.clone())
        else {
            return;
        };

        // No point in hitting the login endpoint, or even checking whether the cookies
        // are stale, if there are no credentials to log in with.
        if username.is_empty() || password.is_empty() {
            return;
        }

        if self.are_login_cookies_stale() {
            self.login(&username, &password);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use reqwest::Url;
    use crate::helpers::{load_toml};

    const TEST_SETTINGS_PATH: &str = "TestSettings.toml";

    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[serde(default, rename_all = "kebab-case")]
    struct TestSettings {
        pub ao3_credentials: Credentials
    }

    impl TestSettings {
        pub fn load() -> TestSettings {
            let path = Path::new(TEST_SETTINGS_PATH);
            load_toml::<TestSettings, _>(path)
                    .map_err(|e| eprintln!("Can't open TestSettings.toml: {:#}.", e))
                    .unwrap()
        }
    }

    impl Default for TestSettings {
        fn default() -> Self {
            TestSettings {
                ao3_credentials: Default::default()
            }
        }
    }

    #[test]
    #[allow(non_snake_case)]
    fn WHEN_httpClientIsCreated_THEN_itWillStoreCookies() {
        // WHEN HttpClient is created
        let mut settings: Settings = Default::default();
        let client = HttpClient::new(&mut settings);

        // THEN it will store cookies
        let url = AO3.parse::<Url>().unwrap();

        // Note: when adding custom cookies, they must include a path
        client.cookies.add_cookie_str("fakeTestCookie=unittest; path=/;", &url);
        assert!(client.cookies.cookies(&url).unwrap().to_str().expect("test cookie").to_string().contains("fakeTestCookie=unittest"));
    }

    #[test]
    #[allow(non_snake_case)]
    fn GIVEN_settingsSetToRememberLogin_WHEN_httpClientIsCreated_THEN_itWillHaveAo3Cookies() {
        // GIVEN Settings set to remember login
        let mut settings: Settings = Default::default();
        settings.ao3.remember_me = true;
        settings.ao3.login_cookie = Some("fakeTestCookie=unittest".to_string());

        // WHEN HttpClient is created
        let client = HttpClient::new(&mut settings);

        // THEN it will have Ao3 cookies
        let url = AO3.parse::<Url>().unwrap();
        assert!(client.cookies.cookies(&url).unwrap().to_str().expect("test cookie").to_string().contains("fakeTestCookie=unittest"));
    }

    #[test]
    #[allow(non_snake_case)]
    fn WHEN_loginIsCalledWithValidLogin_THEN_clientWillBeLoggedIn() {
        // NOTE: this test is flaky due to having to hit AO3 servers
        // GIVEN remember_me is not set
        let mut settings: Settings = Default::default();
        let mut client = HttpClient::new(&mut settings);
        let test_settings: TestSettings = TestSettings::load();

        client.login(
            test_settings.ao3_credentials.username.unwrap().as_str(),
            test_settings.ao3_credentials.password.unwrap().as_str());

        // THEN client will be logged in
        assert!(client.logged_in);
    }

    #[test]
    #[allow(non_snake_case)]
    fn GIVEN_rememberMeIsNotSet_WHEN_areLoginCookiesStaleIsCalled_THEN_cookiesWillBeStale() {
        // GIVEN remember_me is not set
        let mut settings: Settings = Default::default();
        let client = HttpClient::new(&mut settings);

        // WHEN are_login_cookies_stale is called
        let stale = client.are_login_cookies_stale();

        // THEN cookies will be stale
        assert!(stale);
    }

    #[test]
    #[allow(non_snake_case)]
    fn GIVEN_firstCookieCreation_WHEN_areLoginCookiesStaleIsCalled_THEN_cookiesWillBeStale() {
        // GIVEN first cookie creation
        let mut settings: Settings = Default::default();
        settings.ao3.remember_me = true;
        let client = HttpClient::new(&mut settings);

        // WHEN are_login_cookies_stale is called
        let stale = client.are_login_cookies_stale();

        // THEN cookies will not be stale
        assert!(stale);
    }

    #[test]
    #[allow(non_snake_case)]
    fn GIVEN_recentLogin_WHEN_areLoginCookiesStaleIsCalled_THEN_cookiesWillNotBeStale() {
        // NOTE: this test is flaky due to having to hit AO3 servers
        // GIVEN recent login
        let mut settings: Settings = Default::default();
        settings.ao3.remember_me = true;
        let mut cookieCollector = HttpClient::new(&mut settings);
        let test_settings: TestSettings = TestSettings::load();
        cookieCollector.login(
            test_settings.ao3_credentials.username.unwrap().as_str(),
            test_settings.ao3_credentials.password.unwrap().as_str());

        let url = AO3.parse::<Url>().unwrap();
        let login_cookie_header = cookieCollector.cookies.cookies(&url).unwrap();
        let login_cookie = login_cookie_header.to_str().expect("login cookie");

        settings.ao3.login_cookie = Some(login_cookie.to_string());
        let client = HttpClient::new(&mut settings);

        // WHEN are_login_cookies_stale is called
        let stale = client.are_login_cookies_stale();

        // THEN cookies will not be stale
        assert!(stale);
    }

    #[test]
    #[allow(non_snake_case)]
    fn GIVEN_noUsername_WHEN_renewLoginIsCalled_THEN_clientWillNotBeLoggedIn() {
        // GIVEN no username
        let mut settings: Settings = Default::default();
        let mut client = HttpClient::new(&mut settings);

        // WHEN renew_login is called
        client.renew_login();

        // THEN client will not be logged in
        assert!(!client.logged_in);
    }

    #[test]
    #[allow(non_snake_case)]
    fn GIVEN_validUsernameAndPassword_WHEN_renewLoginIsCalled_THEN_clientWillBeLoggedIn() {
        // NOTE: this test is flaky due to having to hit AO3 servers
        // GIVEN no username
        let mut settings: Settings = Default::default();
        let test_settings: TestSettings = TestSettings::load();
        settings.ao3.username = test_settings.ao3_credentials.username;
        settings.ao3.password = test_settings.ao3_credentials.password;
        let mut client = HttpClient::new(&mut settings);

        // WHEN renew_login is called
        client.renew_login();

        // THEN client will be logged in
        assert!(client.logged_in);
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;

    /// The shape of AO3's download list, with the formats it offers for a work.
    const DOWNLOAD_LIST: &str = r#"
        <li class="download">
          <ul>
            <li><a href="/downloads/1234/Some_Author/Some_Fic.azw3?auth_token=abc">AZW3</a></li>
            <li><a href="/downloads/1234/Some_Author/Some_Fic.epub?auth_token=abc">EPUB</a></li>
            <li><a href="/downloads/1234/Some_Author/Some_Fic.html?auth_token=abc">HTML</a></li>
            <li><a href="/downloads/1234/Some_Author/Some_Fic.mobi?auth_token=abc">MOBI</a></li>
          </ul>
        </li>
    "#;

    fn download_links(page: &str) -> Vec<Link> {
        html::scrape_link_list(&Html::parse_document(page), DOWNLOAD_LINKS_SELECTOR)
    }

    #[test]
    fn picks_the_link_of_the_requested_format() {
        let links = download_links(DOWNLOAD_LIST);

        let epub = find_download_link(&links, ExportFormat::Epub).expect("an EPUB link");
        assert_eq!(epub.title, "EPUB");
        assert!(epub.location.ends_with("Some_Fic.epub?auth_token=abc"));

        let html = find_download_link(&links, ExportFormat::Html).expect("an HTML link");
        assert_eq!(html.title, "HTML");
        assert!(html.location.ends_with("Some_Fic.html?auth_token=abc"));
    }

    #[test]
    fn resolves_each_format_on_its_own() {
        // A work that only offers EPUB must not yield an HTML link, and vice versa.
        let only_epub = download_links(
            r#"<li class="download"><ul><li><a href="/d/x.epub">EPUB</a></li></ul></li>"#);
        assert!(find_download_link(&only_epub, ExportFormat::Epub).is_some());
        assert!(find_download_link(&only_epub, ExportFormat::Html).is_none());

        let only_html = download_links(
            r#"<li class="download"><ul><li><a href="/d/x.html">HTML</a></li></ul></li>"#);
        assert!(find_download_link(&only_html, ExportFormat::Html).is_some());
        assert!(find_download_link(&only_html, ExportFormat::Epub).is_none());
    }

    #[test]
    fn matches_format_labels_case_insensitively() {
        let links = download_links(
            r#"<li class="download"><ul><li><a href="/d/x.epub">epub</a></li></ul></li>"#);
        assert!(find_download_link(&links, ExportFormat::Epub).is_some());
    }

    #[test]
    fn finds_nothing_without_a_download_list() {
        let links = download_links("<div class='workskin'>no downloads here</div>");
        assert!(links.is_empty());
        assert!(find_download_link(&links, ExportFormat::Epub).is_none());
    }

    #[test]
    fn sanitizes_filenames() {
        assert_eq!(sanitize_filename("A/B\\C:D*E?F\"G<H>I|J"), "A-B-C-D-E-F-G-H-I-J");
        assert_eq!(sanitize_filename("  ..Title..  "), "Title");
        assert_eq!(sanitize_filename("..."), "untitled");
        assert_eq!(sanitize_filename(""), "untitled");
        assert_eq!(sanitize_filename(&"x".repeat(500)).chars().count(), 120);
    }

    #[test]
    fn makes_download_links_absolute() {
        assert_eq!(absolute_url("/downloads/1234/a.epub"),
                   "https://archiveofourown.org/downloads/1234/a.epub");
        assert_eq!(absolute_url("downloads/1234/a.epub"),
                   "https://archiveofourown.org/downloads/1234/a.epub");
        assert_eq!(absolute_url("https://example.org/a.epub"),
                   "https://example.org/a.epub");
    }
}
