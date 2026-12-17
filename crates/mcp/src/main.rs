//! `minutely-mcp`: a read-only MCP server over the meetings, for Claude Desktop
//! and Claude Code. It speaks MCP on stdin/stdout and never uses the network;
//! meeting text only leaves the laptop through the Claude client that asked.
//! Logs go to stderr.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use store::Store;

const INSTRUCTIONS: &str = "Minutely holds the user's own meeting notes, recorded and kept on this laptop. \
Use search_meetings with a few keywords (not a whole question) to find meetings about a topic, \
list_meetings for meetings in a date range, and get_meeting to read one. \
Answer from the notes first; read the transcript only when the notes don't settle the question or exact wording matters. \
Always say which meeting (title and date) an answer comes from. \
In transcripts, \"Me\" is the user. Lines from the other side are labelled with the speaker's name, matched by Minutely or the user; \
\"Speaker 1\", \"Speaker 2\" and so on are each one voice whose name isn't known, numbered afresh in every meeting; \
\"Others\" is anyone else on the call, not told apart. Don't guess who an unnamed voice is.";

#[derive(Deserialize, JsonSchema)]
struct ListArgs {
    /// First day to include, as YYYY-MM-DD (local time). Leave out for no lower bound.
    from: Option<String>,
    /// Last day to include, as YYYY-MM-DD (local time). Leave out for no upper bound.
    to: Option<String>,
    /// Only meetings this person was invited to or organized, from the calendar,
    /// e.g. "Priya" or "Priya Raman". Part of a name is enough.
    attendee: Option<String>,
    /// How many meetings to return, newest first. Default 50, at most 200.
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
struct SearchArgs {
    /// A few keywords, e.g. "pricing launch". Every word must match; if none
    /// does, meetings with any of the words are returned instead.
    query: String,
    /// How many meetings to return. Default 10, at most 50.
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
struct GetArgs {
    /// The meeting's id, e.g. 2026-12-15_091408, from list_meetings or search_meetings.
    id: String,
    /// Include the transcript. It's long; ask for it only when the notes aren't enough.
    #[serde(default)]
    include_transcript: bool,
    /// For a long transcript that comes in parts: which part to return (from 1).
    /// Parts after the first come without the notes.
    transcript_part: Option<usize>,
}

#[derive(Clone)]
struct Minutely;

/// Where the meetings are, read on every call so a changed notes folder is followed.
fn store() -> Store {
    Store::locate()
}

#[tool_router]
impl Minutely {
    #[tool(description = "List the user's recorded meetings in a date range, newest first, with title, who was invited \
(from the calendar), length and id. With attendee, only the meetings with that person, e.g. for \"my last meeting with Priya\".")]
    async fn list_meetings(&self, Parameters(a): Parameters<ListArgs>) -> Result<String, String> {
        minutely_mcp::list_meetings(&store(), a.from.as_deref(), a.to.as_deref(), a.attendee.as_deref(), a.limit)
    }

    #[tool(description = "Search the user's meetings (titles, who was invited, notes, their own bullets and transcripts) by keywords. \
Returns the best matches with a snippet showing where each matched, and the id to read it with get_meeting.")]
    async fn search_meetings(&self, Parameters(a): Parameters<SearchArgs>) -> Result<String, String> {
        minutely_mcp::search_meetings(&store(), &store::index_path(), &a.query, a.limit)
    }

    #[tool(description = "Read one meeting: who was invited (from the calendar), its notes (summary, decisions, \
action items), the user's own bullets, and, if asked for, the transcript.")]
    async fn get_meeting(&self, Parameters(a): Parameters<GetArgs>) -> Result<String, String> {
        minutely_mcp::get_meeting(&store(), &a.id, a.include_transcript, a.transcript_part)
    }
}

#[tool_handler]
impl ServerHandler for Minutely {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("minutely-mcp", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let service = match Minutely.serve(rmcp::transport::stdio()).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("minutely-mcp: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = service.waiting().await {
        eprintln!("minutely-mcp: {e}");
        std::process::exit(1);
    }
}
