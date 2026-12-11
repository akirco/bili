# bili


## 安装
```
cargo install --git https://github.com/akirco/bili.git --features cli
```

## TLS 后端

`bili` 默认启用 `rustls`，并使用 **ring** 作为 crypto provider，不会编译 `aws-lc-rs`。`reqwest` 仍然设置 `default-features = false`。如果调用方想换 TLS 实现，需要关闭 default features，并重新启用需要的 API 模块：

```toml
# 使用平台 TLS（Linux OpenSSL / macOS Secure Transport / Windows SChannel）
bili = { version = "0.1", default-features = false, features = ["video", "user", "native-tls"] }

# 使用 rustls，但自己选择并安装 crypto provider
bili = { version = "0.1", default-features = false, features = ["video", "rustls-no-provider"] }
```

`rustls-no-provider` 不会内置 provider，需要在构建客户端前安装。例如继续使用 `ring`：

```rust
#[allow(deprecated)] // ring hasn't implemented post-quantum key exchange
rustls::crypto::ring::default_provider()
    .install_default()
    .expect("install rustls provider");
```

注意 rustls 从 0.23.48 起把 `ring::default_provider()` 标成了 deprecated（ring 不支持后量子算法），但默认的 `rustls` feature 仍然使用它；需要后量子算法时请改用 `rustls-no-provider` 并自行安装其他 provider。

注意 Cargo feature 是叠加的：如果依赖树里其他 crate 打开了 reqwest 的 TLS feature，最终仍可能同时编译多个后端。`bili` 自身只使用 `BiliClientBuilder` 构建的客户端，因此实际生效的是 reqwest 在该次构建中选中的后端。


## 使用

```bash
Bilibili API CLI

Usage: bili [OPTIONS] [COMMAND]

Commands:
  info              Get video info [requires: --bvid]
  popular           Popular videos [options: --pn|--ps]
  related           Related recommendations [requires: --bvid]
  rcmd              Homepage recommendations [options: --ps]
  hot               Ranking by region [options: --pn|--ps|--rid]
  user              User profile [requires: --mid]
  mine              Get current logged-in users own info
  user-videos       User submitted videos [requires: --mid]
  user-stat         User stats [requires: --mid]
  followings        Following list [options: --mid]
  follow            Follow a user [requires: --fid]
  unfollow          Unfollow a user [requires: --fid]
  user-batch-follow Batch follow users [requires: --fids]
  user-batch-block  Batch block users [requires: --fids]
  search            Search [requires: --keyword]
  hot-search        Hot search words [options: --limit]
  comments          Comment list [requires: --oid]
  add-comment       Post a comment [requires: --oid, --message]
  comment-like      Like/unlike a comment [requires: --oid, --rpid]
  comment-hate      Dislike/undo a comment [requires: --oid, --rpid]
  comment-delete    Delete a comment [requires: --oid, --rpid]
  comment-top       Pin/unpin a comment [requires: --oid, --rpid]
  comment-report    Report a comment [requires: --oid, --rpid, --reason]
  fav-list          Favorite folder list [options: --mid]
  fav-items         Favorite folder contents [requires: --media-id]
  has-favorite      Check if video is favorited [requires: --bvid]
  fav-create        Create a favorite folder [requires: --title]
  fav-edit          Edit a favorite folder [requires: --media-id, --title]
  fav-delete        Delete favorite folders [requires: --media-ids]
  fav-add           Add a video to a favorite folder [requires: --bvid, --media-id]
  fav-remove        Remove a video from a favorite folder [requires: --bvid, --media-id]
  fav-clean         Remove all videos from a favorite folder [requires: --media-id]
  danmaku           Danmaku list [requires: --bvid]
  send-danmaku      Send danmaku [requires: --bvid, --message]
  danmaku-recall    Recall a danmaku [requires: --dmid, --cid]
  history           Watch history [options: --max|--view-at|--business|--ps]
  history-del       Delete one watch-history record [requires: --aid]
  history-clear     Clear all watch history
  toview            Watch later list
  toview-add        Add video to watch later [requires: --bvid]
  toview-del        Remove a video from watch later [options: --aid|--viewed]
  toview-clear      Clear watch later list
  login             Login via QR code
  like              Like a video [requires: --bvid]
  coin              Coin a video [requires: --bvid]
  triple            Triple like+coin+fav [requires: --bvid]
  subtitle          Subtitle list [requires: --bvid]
  subtitle-summary  Subtitle summary [requires: --bvid]
  audio             Audio stream URL [requires: --sid]
  live-search        Search live rooms [requires: --keyword]
  live-media         Live stream URLs [requires: --room]
  live-categories    Live category (area) list
  live-area          Live rooms in one category [requires: --parent, --area]
  playurl           Video play URL [requires: --bvid]
  download          Download video [options: --dir|--page|--qn|--fourk|--audio-only]
  help              Print this message or the help of the given subcommand(s)

Options:
      --cookies <COOKIES>    Cookie string (SESSDATA=xx; `bili_jct=xx`)
      --raw                  Output raw JSON (single line)
      --compact              Output data field only
      --completions <SHELL>  Generate shell completions (bash/zsh/fish/powershell/elvish)
  -h, --help                 Print help
```

> 所有视频相关命令统一使用 `--bvid`，`aid`/`cid` 由程序自动解析；多P 视频可用 `--page` 指定分P（默认 P1）。

> `download` 会下载 DASH 音视频流并用 `ffmpeg` 合并为 mp4，请先安装 `ffmpeg`；`--dir` 不存在时会自动创建，`--page` 可只下载某个分P，`--qn` 指定清晰度（80=1080P、120=4K 等），`--fourk` 允许 4K，`--audio-only` 只下载 `.m4a` 音轨。大文件下载使用独立的无总超时客户端，并支持基于 `Range` 的断点续传；中断后重新执行同一命令即可继续。

> `fav-list` 返回的 `id` 才是 `fav-items --media-id` 需要的收藏夹 media_id；`fid` 是旧版短 id，不要混用。

> `audio` 是 B 站历史音频接口（音频区已停止投稿），目前仍可播放历史音频，付费音频仅返回试听片段。

> 直播相关：
>
> - `live-search --keyword 原神` 搜直播间，结果里的 `cate_name`/`title` 命中关键字时会带
>   `<em>` 高亮标签，库侧用 `cate_name_text()` / `title_text()` 取纯文本。
> - `live-media --room 6` 返回「协议 → 格式 → 编码 → 地址」四层结构，用 `--urls` 只打印
>   可直接播放的地址（`--flv` 把 HTTP-FLV 排到最前）。注意 `ts` 与 `fmp4` 都是 HLS
>   （地址是 m3u8），只有 `flv` 是 FLV；拉流时需带 `Referer: https://live.bilibili.com/`。
> - `live-categories` 返回父分区 + 子分区；`--flat` 拍平成一维列表。
>   该接口父分区 `id` 是数字、子分区 `id` 是字符串，库侧分别保留原始类型。
> - `live-area --parent 2 --area 86` 取某个分区**当前正在直播**的房间（一页 40 条，
>   按人气排序），`--area 0` 表示整个父分区，`--pn` 翻页。
>   这个接口要登录：匿名请求会被风控拦成 `-352`。它还需要一个从分区页 HTML 里
>   抓出来的 `access_id` 令牌（`w_webid`），库侧会自动去取并按分区缓存。

## License

MIT

## 参考

[BAC](https://github.com/pskdje/bilibili-API-collect/)
