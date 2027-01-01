use crate::client::{ApiTransport, BiliResponse, FormBuilder, Params};
use crate::error::BiliError;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone)]
pub struct MessageClient {
    client: Arc<ApiTransport>,
}

impl MessageClient {
    pub(crate) fn new(inner: Arc<ApiTransport>) -> Self {
        Self { client: inner }
    }

    /// List private-message sessions for the current account.
    ///
    /// `GET https://api.vc.bilibili.com/session_svr/v1/session_svr/get_sessions`
    pub async fn sessions(
        &self,
        page_size: Option<i64>,
    ) -> Result<BiliResponse<SessionListResult>, BiliError> {
        let params = Params::new()
            .push_val("session_type", 1)
            .push_val("group_1", 0)
            .push_val("page_size", page_size.unwrap_or(30));
        self.client
            .get(
                "https://api.vc.bilibili.com/session_svr/v1/session_svr/get_sessions",
                params,
            )
            .await
    }

    /// Fetch messages in one private-message session.
    ///
    /// `GET https://api.vc.bilibili.com/svr_sync/v1/svr_sync/fetch_session_msgs`
    ///
    /// - `talker_id`: the other user's id
    pub async fn messages(
        &self,
        talker_id: i64,
        size: Option<i64>,
    ) -> Result<BiliResponse<MessageListResult>, BiliError> {
        let params = Params::new()
            .push_val("talker_id", talker_id)
            .push_val("session_type", 1)
            .push_val("size", size.unwrap_or(20));
        self.client
            .get(
                "https://api.vc.bilibili.com/svr_sync/v1/svr_sync/fetch_session_msgs",
                params,
            )
            .await
    }

    /// Send a plain-text private message.
    ///
    /// `POST https://api.vc.bilibili.com/web_im/v1/web_im/send_msg`
    pub async fn send(
        &self,
        receiver_id: i64,
        text: &str,
    ) -> Result<BiliResponse<serde_json::Value>, BiliError> {
        let sender_uid = self.client.current_uid()?;
        let csrf = self.client.csrf()?;
        let content = serde_json::json!({ "content": text }).to_string();
        let form = FormBuilder::new()
            .push_val("msg[sender_uid]", sender_uid)
            .push_val("msg[receiver_id]", receiver_id)
            .push_val("msg[receiver_type]", 1)
            .push_val("msg[msg_type]", 1)
            .push("msg[content]", content)
            .csrf(csrf)
            .build();
        self.client
            .post(
                "https://api.vc.bilibili.com/web_im/v1/web_im/send_msg",
                &form,
            )
            .await
    }

    /// Notifications for replies to the current user's comments.
    ///
    /// `GET https://api.bilibili.com/x/msgfeed/reply`
    pub async fn replies(&self, ps: Option<i64>) -> Result<BiliResponse<ReplyFeed>, BiliError> {
        let params = Params::new()
            .push("platform", "web")
            .push_val("build", 0)
            .push("mobi_app", "web")
            .push_val("ps", ps.unwrap_or(20));
        self.client
            .get("https://api.bilibili.com/x/msgfeed/reply", params)
            .await
    }

    /// Notifications for comments that @-mention the current user.
    ///
    /// `GET https://api.bilibili.com/x/msgfeed/at`
    pub async fn ats(&self, ps: Option<i64>) -> Result<BiliResponse<ReplyFeed>, BiliError> {
        let params = Params::new()
            .push("platform", "web")
            .push_val("build", 0)
            .push("mobi_app", "web")
            .push_val("ps", ps.unwrap_or(20));
        self.client
            .get("https://api.bilibili.com/x/msgfeed/at", params)
            .await
    }

    /// Notifications for likes the current user received.
    ///
    /// `GET https://api.bilibili.com/x/msgfeed/like`
    pub async fn likes(&self, ps: Option<i64>) -> Result<BiliResponse<LikeFeed>, BiliError> {
        let params = Params::new()
            .push("platform", "web")
            .push_val("build", 0)
            .push("mobi_app", "web")
            .push_val("ps", ps.unwrap_or(20));
        self.client
            .get("https://api.bilibili.com/x/msgfeed/like", params)
            .await
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct SessionListResult {
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub session_list: Vec<Session>,
    pub has_more: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct Session {
    pub talker_id: i64,
    pub session_type: i64,
    pub unread_count: i64,
    pub last_msg: Option<SessionLastMessage>,
    pub account_info: Option<SessionAccount>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct SessionLastMessage {
    pub sender_uid: i64,
    pub receiver_id: i64,
    pub receiver_type: i64,
    pub msg_type: i64,
    pub timestamp: i64,
    pub content: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct SessionAccount {
    pub name: String,
    pub face: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct MessageListResult {
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub messages: Vec<Message>,
    pub has_more: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct Message {
    pub sender_uid: i64,
    pub receiver_id: i64,
    pub receiver_type: i64,
    pub msg_type: i64,
    pub timestamp: i64,
    pub content: String,
}

/// The user attached to a message-feed notification.
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct FeedUser {
    pub mid: i64,
    pub nickname: String,
    pub avatar: String,
    pub follow: bool,
    pub fans: Option<i64>,
    pub mid_link: Option<String>,
}

/// Pagination cursor of a notification feed.
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct FeedCursor {
    pub is_end: bool,
    pub id: Option<i64>,
    pub time: Option<i64>,
}

/// A reply or @ notification feed (reply and at endpoints share the shape).
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct ReplyFeed {
    pub cursor: FeedCursor,
    pub items: Vec<ReplyFeedItem>,
    pub last_view_at: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct ReplyFeedItem {
    pub id: i64,
    pub user: FeedUser,
    pub item: ReplyFeedDetail,
    pub counts: i64,
    pub is_multi: i64,
    pub reply_time: i64,
    pub at_time: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct ReplyFeedDetail {
    pub subject_id: i64,
    pub root_id: i64,
    pub source_id: i64,
    pub target_id: i64,
    pub r#type: String,
    pub business_id: i64,
    pub business: String,
    pub title: String,
    pub desc: String,
    pub uri: String,
    pub native_uri: String,
    pub root_reply_content: String,
    pub source_content: String,
    pub target_reply_content: String,
    pub image: String,
    pub detail_title: String,
    pub message: String,
}

/// A likes notification feed.
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LikeFeed {
    pub latest: LikeFeedPage,
    pub total: LikeFeedPage,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LikeFeedPage {
    pub cursor: FeedCursor,
    pub items: Vec<LikeFeedItem>,
    pub last_view_at: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LikeFeedItem {
    pub id: i64,
    pub users: Vec<FeedUser>,
    pub item: LikeFeedDetail,
    pub counts: i64,
    pub like_time: i64,
    pub notice_state: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LikeFeedDetail {
    pub item_id: i64,
    pub pid: i64,
    pub r#type: String,
    pub business: String,
    pub business_id: i64,
    pub title: String,
    pub desc: String,
    pub image: String,
    pub uri: String,
    pub detail_name: String,
    pub native_uri: String,
    pub ctime: i64,
}
