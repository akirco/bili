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
            .push_val("page_size", page_size.unwrap_or(20));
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
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct SessionListResult {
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
