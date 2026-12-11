use crate::client::Mid;
use crate::client::{ApiTransport, BiliResponse, FormBuilder, Params};
use crate::error::BiliError;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone)]
pub struct FavClient {
    client: Arc<ApiTransport>,
}

impl FavClient {
    pub(crate) fn new(inner: Arc<ApiTransport>) -> Self {
        Self { client: inner }
    }

    /// Get favorite folder details
    ///
    /// `GET https://api.bilibili.com/x/v3/fav/folder/info`
    ///
    /// - `media_id`: favorite folder id
    pub async fn folder_info(
        &self,
        media_id: i64,
    ) -> Result<BiliResponse<FavFolderInfo>, BiliError> {
        let params = Params::new().push_val("media_id", media_id);
        self.client
            .get("https://api.bilibili.com/x/v3/fav/folder/info", params)
            .await
    }

    /// Get the list of favorite folders created by a user
    ///
    /// `GET https://api.bilibili.com/x/v3/fav/folder/created/list-all`
    ///
    /// - `up_mid`: target user mid
    /// - `r#type`: resource type (default 2 = video)
    /// - `rid`: resource avid (optional)
    pub async fn folder_list_all(
        &self,
        up_mid: i64,
        r#type: Option<i64>,
        rid: Option<i64>,
    ) -> Result<BiliResponse<FavFolderListResult>, BiliError> {
        let mut params = Params::new()
            .push_val("up_mid", up_mid)
            .push_val("type", r#type.unwrap_or(2))
            .push("web_location", "333.999");
        if let Some(r) = rid {
            params = params.push_val("rid", r);
        }
        self.client
            .get(
                "https://api.bilibili.com/x/v3/fav/folder/created/list-all",
                params,
            )
            .await
    }

    /// Get the list of favorite folders collected by a user
    ///
    /// `GET https://api.bilibili.com/x/v3/fav/folder/collected/list`
    ///
    /// - `up_mid`: target user mid
    /// - `ps`: number of items per page
    /// - `pn`: page number
    pub async fn collected_list(
        &self,
        up_mid: i64,
        ps: Option<i64>,
        pn: Option<i64>,
    ) -> Result<BiliResponse<FavFolderListResult>, BiliError> {
        let mut params = Params::new().push_val("up_mid", up_mid);
        if let Some(p) = ps {
            params = params.push_val("ps", p);
        }
        if let Some(p) = pn {
            params = params.push_val("pn", p);
        }
        self.client
            .get(
                "https://api.bilibili.com/x/v3/fav/folder/collected/list",
                params,
            )
            .await
    }

    /// Batch get favorite resource info
    ///
    /// `GET https://api.bilibili.com/x/v3/fav/resource/infos`
    ///
    /// - `resources`: resource list (format: "avid:type,avid:type,...")
    /// - `platform`: platform
    pub async fn resource_infos(
        &self,
        resources: &str,
        platform: Option<&str>,
    ) -> Result<Vec<FavResource>, BiliError> {
        let mut params = Params::new().push("resources", resources);
        if let Some(p) = platform {
            params = params.push("platform", p);
        }
        self.client
            .get::<Vec<FavResource>>("https://api.bilibili.com/x/v3/fav/resource/infos", params)
            .await?
            .into_data("fav.resource_infos")
    }

    /// Get the content list of a favorite folder
    ///
    /// `GET https://api.bilibili.com/x/v3/fav/resource/list`
    ///
    /// - `media_id`: favorite folder id
    /// - `tid`: category tid
    /// - `keyword`: keyword
    /// - `r#type`: resource type
    /// - `pn`: page number
    /// - `ps`: number of items per page (default 20)
    /// - `platform`: platform
    #[allow(clippy::too_many_arguments)]
    pub async fn resource_list(
        &self,
        media_id: i64,
        tid: Option<i64>,
        keyword: Option<&str>,
        r#type: Option<i64>,
        pn: Option<i64>,
        ps: Option<i64>,
        platform: Option<&str>,
    ) -> Result<BiliResponse<FavResourceListResult>, BiliError> {
        let mut params = Params::new().push_val("media_id", media_id);
        if let Some(t) = tid {
            params = params.push_val("tid", t);
        }
        if let Some(k) = keyword {
            params = params.push("keyword", k);
        }
        if let Some(t) = r#type {
            params = params.push_val("type", t);
        }
        if let Some(p) = pn {
            params = params.push_val("pn", p);
        }
        params = params.push_val("ps", ps.unwrap_or(20));
        if let Some(p) = platform {
            params = params.push("platform", p);
        }
        self.client
            .get("https://api.bilibili.com/x/v3/fav/resource/list", params)
            .await
    }

    /// Get the list of favorite resource ids
    ///
    /// `GET https://api.bilibili.com/x/v3/fav/resource/ids`
    ///
    /// - `media_id`: favorite folder id
    /// - `platform`: platform
    pub async fn resource_ids(
        &self,
        media_id: i64,
        platform: Option<&str>,
    ) -> Result<Vec<FavResourceId>, BiliError> {
        let mut params = Params::new().push_val("media_id", media_id);
        if let Some(p) = platform {
            params = params.push("platform", p);
        }
        self.client
            .get::<Vec<FavResourceId>>("https://api.bilibili.com/x/v3/fav/resource/ids", params)
            .await?
            .into_data("fav.resource_ids")
    }

    /// Create a favorite folder
    ///
    /// `POST https://api.bilibili.com/x/v3/fav/folder/add`
    ///
    /// - `title`: favorite folder title
    /// - `intro`: favorite folder description
    /// - `privacy`: whether private (0 = public, 1 = private)
    /// - `cover`: favorite folder cover url
    pub async fn folder_add(
        &self,
        title: &str,
        intro: Option<&str>,
        privacy: Option<i64>,
        cover: Option<&str>,
    ) -> Result<BiliResponse<FavFolderInfo>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new()
            .push("title", title)
            .push_opt("intro", intro)
            .push_opt_val("privacy", privacy)
            .push_opt("cover", cover)
            .csrf(csrf)
            .build();

        self.client
            .post("https://api.bilibili.com/x/v3/fav/folder/add", &form)
            .await
    }

    /// Edit a favorite folder
    ///
    /// `POST https://api.bilibili.com/x/v3/fav/folder/edit`
    ///
    /// - `media_id`: favorite folder id
    /// - `title`: favorite folder title
    /// - `intro`: favorite folder description
    /// - `privacy`: whether private (0 = public, 1 = private)
    /// - `cover`: favorite folder cover url
    pub async fn folder_edit(
        &self,
        media_id: i64,
        title: &str,
        intro: Option<&str>,
        privacy: Option<i64>,
        cover: Option<&str>,
    ) -> Result<BiliResponse<FavFolderInfo>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new()
            .push_val("media_id", media_id)
            .push("title", title)
            .push_opt("intro", intro)
            .push_opt_val("privacy", privacy)
            .push_opt("cover", cover)
            .csrf(csrf)
            .build();

        self.client
            .post("https://api.bilibili.com/x/v3/fav/folder/edit", &form)
            .await
    }

    /// Delete a favorite folder
    ///
    /// `POST https://api.bilibili.com/x/v3/fav/folder/del`
    ///
    /// - `media_ids`: list of favorite folder ids (comma-separated)
    pub async fn folder_del(
        &self,
        media_ids: &str,
    ) -> Result<BiliResponse<EmptyDataResult>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new()
            .push("media_ids", media_ids)
            .csrf(csrf)
            .build();

        self.client
            .post("https://api.bilibili.com/x/v3/fav/folder/del", &form)
            .await
    }

    /// Copy favorite resources to another favorite folder
    ///
    /// `POST https://api.bilibili.com/x/v3/fav/resource/copy`
    ///
    /// - `src_media_id`: source favorite folder id
    /// - `tar_media_id`: target favorite folder id
    /// - `mid`: user mid
    /// - `resources`: resource list (format: "avid:type,avid:type,...")
    /// - `platform`: platform
    pub async fn resource_copy(
        &self,
        src_media_id: i64,
        tar_media_id: i64,
        mid: i64,
        resources: &str,
        platform: Option<&str>,
    ) -> Result<BiliResponse<EmptyDataResult>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new()
            .push_val("src_media_id", src_media_id)
            .push_val("tar_media_id", tar_media_id)
            .push_val("mid", mid)
            .push("resources", resources)
            .push_opt("platform", platform)
            .csrf(csrf)
            .build();

        self.client
            .post("https://api.bilibili.com/x/v3/fav/resource/copy", &form)
            .await
    }

    /// Move favorite resources to another favorite folder
    ///
    /// `POST https://api.bilibili.com/x/v3/fav/resource/move`
    ///
    /// - `src_media_id`: source favorite folder id
    /// - `tar_media_id`: target favorite folder id
    /// - `mid`: user mid
    /// - `resources`: resource list (format: "avid:type,avid:type,...")
    /// - `platform`: platform
    pub async fn resource_move(
        &self,
        src_media_id: i64,
        tar_media_id: i64,
        mid: i64,
        resources: &str,
        platform: Option<&str>,
    ) -> Result<BiliResponse<EmptyDataResult>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new()
            .push_val("src_media_id", src_media_id)
            .push_val("tar_media_id", tar_media_id)
            .push_val("mid", mid)
            .push("resources", resources)
            .push_opt("platform", platform)
            .csrf(csrf)
            .build();

        self.client
            .post("https://api.bilibili.com/x/v3/fav/resource/move", &form)
            .await
    }

    /// Batch delete favorite resources
    ///
    /// `POST https://api.bilibili.com/x/v3/fav/resource/batch-del`
    ///
    /// - `media_id`: favorite folder id
    /// - `resources`: resource list (format: "avid:type,avid:type,...")
    /// - `platform`: platform
    pub async fn resource_batch_del(
        &self,
        media_id: i64,
        resources: &str,
        platform: Option<&str>,
    ) -> Result<BiliResponse<EmptyDataResult>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new()
            .push_val("media_id", media_id)
            .push("resources", resources)
            .push_opt("platform", platform)
            .csrf(csrf)
            .build();

        self.client
            .post(
                "https://api.bilibili.com/x/v3/fav/resource/batch-del",
                &form,
            )
            .await
    }

    /// Clear the content of a favorite folder
    ///
    /// `POST https://api.bilibili.com/x/v3/fav/resource/clean`
    ///
    /// - `media_id`: favorite folder id
    pub async fn resource_clean(
        &self,
        media_id: i64,
    ) -> Result<BiliResponse<EmptyDataResult>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new()
            .push_val("media_id", media_id)
            .csrf(csrf)
            .build();

        self.client
            .post("https://api.bilibili.com/x/v3/fav/resource/clean", &form)
            .await
    }

    /// Add a video to a favorite folder
    ///
    /// `POST https://api.bilibili.com/x/v3/fav/resource/deal`
    ///
    /// - `rid`: video avid
    /// - `add_media_ids`: target favorite folder id list (comma-separated)
    pub async fn add(
        &self,
        rid: i64,
        add_media_ids: i64,
    ) -> Result<BiliResponse<FavDealResult>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new()
            .push_val("rid", rid)
            .push("type", "2")
            .push_val("add_media_ids", add_media_ids)
            .push("platform", "web")
            .csrf(csrf)
            .build();

        self.client
            .post("https://api.bilibili.com/x/v3/fav/resource/deal", &form)
            .await
    }

    /// Favorite resource operation (add/remove)
    ///
    /// `POST https://api.bilibili.com/x/v3/fav/resource/deal`
    ///
    /// - `rid`: resource id (video avid)
    /// - `r#type`: resource type (2 = video)
    /// - `add_media_ids`: list of favorite folder ids to add to (comma-separated)
    /// - `del_media_ids`: list of favorite folder ids to remove from (comma-separated)
    pub async fn resource_deal(
        &self,
        rid: i64,
        r#type: i64,
        add_media_ids: Option<&str>,
        del_media_ids: Option<&str>,
    ) -> Result<BiliResponse<FavDealResult>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new()
            .push_val("rid", rid)
            .push_val("type", r#type)
            .push_opt("add_media_ids", add_media_ids)
            .push_opt("del_media_ids", del_media_ids)
            .push("platform", "web")
            .csrf(csrf)
            .build();

        self.client
            .post("https://api.bilibili.com/x/v3/fav/resource/deal", &form)
            .await
    }

    /// Check whether a video is favorited
    ///
    /// `GET https://api.bilibili.com/x/v2/fav/video/favoured`
    ///
    /// - `aid`: video avid
    pub async fn has_favorite(
        &self,
        aid: i64,
    ) -> Result<BiliResponse<FavHasFavoriteResult>, BiliError> {
        let params = Params::new().push_val("aid", aid);
        self.client
            .get("https://api.bilibili.com/x/v2/fav/video/favoured", params)
            .await
    }

    /// Get the list of favorite folders created by a user (simplified)
    ///
    /// `GET https://api.bilibili.com/x/v3/fav/folder/created/list-all`
    ///
    /// - `up_mid`: target user mid
    pub async fn folder_list(
        &self,
        up_mid: i64,
    ) -> Result<BiliResponse<FavFolderListResult>, BiliError> {
        let params = Params::new().push_val("up_mid", up_mid);
        self.client
            .get(
                "https://api.bilibili.com/x/v3/fav/folder/created/list-all",
                params,
            )
            .await
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct FavFolderUpper {
    pub mid: Mid,
    pub name: String,
    pub face: String,
    pub followed: Option<bool>,
    pub vip_type: Option<i64>,
    pub vip_statue: Option<i64>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct FavFolderCntInfo {
    pub collect: i64,
    pub play: i64,
    pub thumb_up: i64,
    pub share: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct FavFolderInfo {
    /// Favorite folder `media_id` (`fav-items --media-id` uses this field)
    pub id: i64,
    /// Favorite folder short id (legacy identifier, not used for the `media_id` parameter)
    pub fid: i64,
    pub mid: Mid,
    pub attr: i64,
    pub title: String,
    pub cover: Option<String>,
    pub upper: Option<FavFolderUpper>,
    pub cover_type: Option<i64>,
    pub cnt_info: Option<FavFolderCntInfo>,
    pub r#type: Option<i64>,
    pub intro: Option<String>,
    pub ctime: Option<i64>,
    pub mtime: Option<i64>,
    pub state: Option<i64>,
    pub fav_state: Option<i64>,
    pub like_state: Option<i64>,
    pub media_count: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct FavFolderListResult {
    pub count: i64,
    pub list: Vec<FavFolderInfo>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct FavResourceUpper {
    pub mid: Mid,
    pub name: String,
    pub face: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct FavResourceCntInfo {
    pub collect: i64,
    pub play: i64,
    pub danmaku: i64,
    pub thumb_up: Option<i64>,
    pub share: Option<i64>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct FavResource {
    pub id: i64,
    pub r#type: i64,
    pub title: String,
    pub cover: String,
    pub intro: String,
    pub page: i64,
    pub duration: i64,
    pub upper: FavResourceUpper,
    pub attr: i64,
    pub cnt_info: FavResourceCntInfo,
    pub link: String,
    pub ctime: i64,
    pub pubtime: i64,
    pub fav_time: i64,
    pub bv_id: String,
    pub bvid: String,
    pub season: Option<serde_json::Value>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct FavResourceListResult {
    pub info: FavFolderInfo,
    /// The endpoint may return `null` when the folder is empty or the arguments are invalid
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub medias: Vec<FavResource>,
    pub has_more: bool,
    pub ttl: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct FavResourceId {
    pub id: i64,
    pub r#type: i64,
    pub bv_id: String,
    pub bvid: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct FavDealResult {
    pub prompt: bool,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct FavHasFavoriteResult {
    pub count: i64,
    pub favoured: bool,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct EmptyDataResult {
    pub data: i64,
}
