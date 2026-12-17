use crate::client::Mid;
use crate::client::{ApiTransport, BiliResponse, FormBuilder, Params};
use crate::error::BiliError;
use crate::video::{VideoDimension, VideoOwner, VideoPage, VideoRights, VideoStat};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone)]
pub struct HistoryClient {
    client: Arc<ApiTransport>,
}

impl HistoryClient {
    pub(crate) fn new(inner: Arc<ApiTransport>) -> Self {
        Self { client: inner }
    }

    /// Get watch history
    ///
    /// `GET https://api.bilibili.com/x/web-interface/history/cursor`
    ///
    /// This endpoint paginates with a cursor rather than a page number: pass the
    /// `max` / `view_at` / `business` values from the previous response's
    /// `data.cursor` back unchanged to get the next page.
    ///
    /// - `max`: history cutoff target id (default 0)
    /// - `view_at`: history cutoff timestamp (default 0, meaning the current time)
    /// - `business`: cutoff target business type (`archive` / `pgc` / `live` / `article`, etc.)
    /// - `ps`: items per page (default 20, max 30)
    pub async fn list(
        &self,
        max: Option<i64>,
        view_at: Option<i64>,
        business: Option<&str>,
        ps: Option<i64>,
    ) -> Result<BiliResponse<HistoryResult>, BiliError> {
        let mut params = Params::new()
            .push_opt_val("max", max)
            .push_opt_val("view_at", view_at)
            .push_opt("business", business);
        params = params.push_val("ps", ps.unwrap_or(20));
        let mut resp = self
            .client
            .get(
                "https://api.bilibili.com/x/web-interface/history/cursor",
                params,
            )
            .await?;
        if let Some(data) = &mut resp.data {
            drop_cursor_item(data, max, view_at);
        }
        Ok(resp)
    }

    /// Delete a watch history entry
    ///
    /// `POST https://api.bilibili.com/x/web-interface/history/del`
    ///
    /// - `aid`: video avid
    pub async fn delete(&self, aid: i64) -> Result<BiliResponse<serde_json::Value>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new()
            .push_val("aid", aid)
            .push("history_type", "archive")
            .push("type", "del")
            .csrf(csrf)
            .build();

        self.client
            .post(
                "https://api.bilibili.com/x/web-interface/history/del",
                &form,
            )
            .await
    }

    /// Clear watch history
    ///
    /// `POST https://api.bilibili.com/x/web-interface/history/clear`
    pub async fn clear(&self) -> Result<BiliResponse<EmptyData>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new().push("type", "clear").csrf(csrf).build();

        self.client
            .post(
                "https://api.bilibili.com/x/web-interface/history/clear",
                &form,
            )
            .await
    }

    /// Report watch progress for a video.
    ///
    /// `POST https://api.bilibili.com/x/v2/history/report`
    ///
    /// - `aid`: video avid
    /// - `cid`: video cid (selects the part)
    /// - `progress`: seconds watched
    pub async fn report(
        &self,
        aid: i64,
        cid: i64,
        progress: i64,
    ) -> Result<BiliResponse<EmptyData>, BiliError> {
        let csrf = self.client.csrf()?;
        let form = FormBuilder::new()
            .push_val("aid", aid)
            .push_val("cid", cid)
            .push_val("progress", progress)
            .push("platform", "android")
            .csrf(csrf)
            .build();
        self.client
            .post("https://api.bilibili.com/x/v2/history/report", &form)
            .await
    }

    /// Get the watch later list
    ///
    /// `GET https://api.bilibili.com/x/v2/history/toview`
    pub async fn toview_list(&self) -> Result<BiliResponse<ToviewResult>, BiliError> {
        self.client
            .get(
                "https://api.bilibili.com/x/v2/history/toview",
                Params::new(),
            )
            .await
    }

    /// Add a video to watch later
    ///
    /// `POST https://api.bilibili.com/x/v2/history/toview/add`
    ///
    /// - `aid`: video avid (choose one of aid or bvid)
    /// - `bvid`: video bvid (choose one of aid or bvid)
    pub async fn toview_add(
        &self,
        aid: Option<i64>,
        bvid: Option<&str>,
    ) -> Result<BiliResponse<serde_json::Value>, BiliError> {
        let csrf = self.client.csrf()?;

        let mut form = FormBuilder::new().csrf(csrf);
        if let Some(aid) = aid {
            form = form.push_val("aid", aid);
        }
        if let Some(bvid) = bvid {
            form = form.push("bvid", bvid);
        }

        self.client
            .post(
                "https://api.bilibili.com/x/v2/history/toview/add",
                &form.build(),
            )
            .await
    }

    /// Remove a video from watch later
    ///
    /// `POST https://api.bilibili.com/x/v2/history/toview/del`
    ///
    /// - `aid`: video avid (delete the specified entry)
    /// - `viewed`: whether to delete watched entries (true=delete all watched entries)
    pub async fn toview_del(
        &self,
        aid: Option<i64>,
        viewed: Option<bool>,
    ) -> Result<BiliResponse<serde_json::Value>, BiliError> {
        let csrf = self.client.csrf()?;

        let mut form = FormBuilder::new().csrf(csrf);
        if let Some(aid) = aid {
            form = form.push_val("aid", aid);
        }
        if let Some(true) = viewed {
            form = form.push("viewed", "true");
        }

        self.client
            .post(
                "https://api.bilibili.com/x/v2/history/toview/del",
                &form.build(),
            )
            .await
    }

    /// Clear the watch later list
    ///
    /// `POST https://api.bilibili.com/x/v2/history/toview/clear`
    pub async fn toview_clear(&self) -> Result<BiliResponse<EmptyData>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new().csrf(csrf).build();

        self.client
            .post("https://api.bilibili.com/x/v2/history/toview/clear", &form)
            .await
    }
}

/// Remove the boundary record that Bilibili repeats when requesting the next
/// cursor page (it returns the item at `max`/`view_at` again as the first row).
fn drop_cursor_item(result: &mut HistoryResult, max: Option<i64>, view_at: Option<i64>) {
    if max.is_none() && view_at.is_none() {
        return;
    }
    let is_boundary = result.list.first().is_some_and(|item| {
        max.is_none_or(|max| item.history.oid == max)
            && view_at.is_none_or(|view_at| item.view_at == view_at)
    });
    if is_boundary {
        result.list.remove(0);
    }
}

/// Empty `data` payload returned by endpoints that only report success.
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct EmptyData {}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(oid: i64, view_at: i64) -> HistoryItem {
        HistoryItem {
            view_at,
            history: HistoryItemHistory {
                oid,
                ..HistoryItemHistory::default()
            },
            ..HistoryItem::default()
        }
    }

    fn result(items: Vec<HistoryItem>) -> HistoryResult {
        HistoryResult {
            list: items,
            ..HistoryResult::default()
        }
    }

    #[test]
    fn drops_repeated_cursor_item() {
        let mut history = result(vec![item(10, 100), item(9, 99)]);
        drop_cursor_item(&mut history, Some(10), Some(100));
        assert_eq!(history.list.len(), 1);
        assert_eq!(history.list[0].history.oid, 9);
    }

    #[test]
    fn keeps_first_page_and_non_matching_items() {
        let mut first_page = result(vec![item(10, 100), item(9, 99)]);
        drop_cursor_item(&mut first_page, None, None);
        assert_eq!(first_page.list.len(), 2);

        let mut different = result(vec![item(11, 101), item(10, 100)]);
        drop_cursor_item(&mut different, Some(10), Some(100));
        assert_eq!(different.list.len(), 2);
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct HistoryItem {
    pub title: String,
    pub long_title: String,
    pub cover: String,
    pub covers: Option<Vec<String>>,
    pub uri: String,
    pub history: HistoryItemHistory,
    pub videos: i64,
    pub author_name: String,
    pub author_face: String,
    pub author_mid: Mid,
    pub view_at: i64,
    pub progress: i64,
    pub badge: String,
    pub show_title: String,
    pub duration: i64,
    pub current: String,
    pub total: i64,
    pub new_desc: String,
    pub is_finish: i64,
    pub is_fav: i64,
    pub kid: i64,
    pub tag_name: String,
    pub live_status: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct HistoryItemHistory {
    pub oid: i64,
    pub epid: i64,
    pub bvid: String,
    pub page: i64,
    pub cid: i64,
    pub part: String,
    pub business: String,
    pub dt: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct HistoryTab {
    #[serde(rename = "type")]
    pub tab_type: String,
    pub name: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct HistoryCursor {
    pub max: i64,
    pub view_at: i64,
    pub business: String,
    pub ps: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct HistoryResult {
    pub list: Vec<HistoryItem>,
    pub has_more: bool,
    pub cursor: HistoryCursor,
    pub tab: Vec<HistoryTab>,
    pub business: String,
    pub ps: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct ToviewItem {
    pub aid: i64,
    pub videos: i64,
    pub tid: i64,
    pub tname: String,
    pub copyright: i64,
    pub pic: String,
    pub title: String,
    pub pubdate: i64,
    pub ctime: i64,
    pub desc: String,
    pub state: i64,
    pub duration: i64,
    pub rights: VideoRights,
    pub owner: VideoOwner,
    pub stat: VideoStat,
    pub dynamic: String,
    pub dimension: VideoDimension,
    pub page: VideoPage,
    pub count: i64,
    pub cid: i64,
    pub progress: i64,
    pub add_at: i64,
    pub bvid: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct ToviewResult {
    pub count: i64,
    pub list: Vec<ToviewItem>,
}
