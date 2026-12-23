# 月姫 Vita

[简体中文](README.md) · [English](README.en.md) · **日本語**

[AuroraWright/knife](https://github.com/AuroraWright/knife) と [mofa-vita](https://github.com/ATSPwang618/mofa-vita) をベースにした『月姫 -A piece of blue glass moon-』の PS Vita／PS TV 向け移植版です。GXM によるネイティブ描画と PS Vita のタッチ操作に対応しています。ゲーム内の表示言語は日本語と簡体字中国語に対応しており、初期設定は簡体字中国語です。

## リリースと謝辞

- **企画責任者**：阡陌
- **開発**：@Sprite-Lisen
- **テスト**：@漫宿之外、@mamamamaaaaaa

『月姫』の PS Vita 移植版をリリースしました！@Sprite-Lisen と私の二人で、約 2 か月かけて開発・移植を行いました。お時間を割いてテストに協力してくださった @漫宿之外 さんと @mamamamaaaaaa さんに、心から感謝します。

不具合がありましたら、[GitHub Issues](https://github.com/ATSPwang618/tsik-vita/issues) までお知らせください。皆さん、ありがとうございます！(๑>؂<๑)

- **プロジェクトサイト**：[月姫 PS Vita 移植版](https://atspwang618.github.io/myvita.github.io/tsik-vita/)
- **ソースコード**：[ATSPwang618/tsik-vita](https://github.com/ATSPwang618/tsik-vita)
- **素材パック**：下記の手順でご自身で作成できます。作者の Telegram グループ、Internet Archive、PSVitaLive の自作ソフトストアでも関連情報を確認できます。
- **PSVitaAlive ストア**：[月姫のストアページ](https://vegettosan.github.io/PSVitaAlive/app.html?title_id=KNIF00541)（掲載されました）。
- **デモ動画**：[Bilibili](https://b23.tv/PBUEnS1)

## スクリーンショット

| PS Vita のホーム画面 | LiveArea |
| --- | --- |
| ![ホーム画面の「月姫」のアプリアイコン](项目截图/2026-12-16-183359.jpg) | ![「月姫」の LiveArea 画面](项目截图/2026-12-16-183414.jpg) |

| タイトル画面 | CG ギャラリー |
| --- | --- |
| ![「月姫」のタイトル画面](项目截图/2026-12-16-183509.jpg) | ![CG ギャラリー](项目截图/2026-12-16-183542.jpg) |

| 簡体字中国語の地の文 | 簡体字中国語の台詞 |
| --- | --- |
| ![学校の場面の地の文](项目截图/2026-12-16-183630.jpg) | ![教室の場面の台詞](项目截图/2026-12-16-183652.jpg) |

## インストール

1. Release の `tsukihime-vita.vpk` を VitaShell でインストールします。
2. ご自身の Switch ダンプと本体から抽出した `prod.keys` を用意します。対応バージョン、素材抽出手順、現在の制限は[データパック抽出ガイド](docs/asset-extraction.ja.md)を参照してください。
3. `assets/` 全体を `ux0:data/TSUKIHIME-RE/assets/` にコピーします。素材を置き換える前に、同階層の `saves/` をバックアップしてください。

### オプション：3 分割の素材パック（TSIKPAK1）

TSIKPAK1 に対応した VPK が必要です。変換済みの素材を、再抽出・デコード・再エンコードすることなくパックできます。

```powershell
python -m vita_asset_pipeline.pack_volumes build dist/TSUKIHIME-RE/assets dist/TSUKIHIME-RE-packed/assets
python -m vita_asset_pipeline.pack_volumes verify dist/TSUKIHIME-RE-packed/assets --assets dist/TSUKIHIME-RE/assets
```

`tsik-assets.001.pak`、`tsik-assets.002.pak`、`tsik-assets.003.pak` の 3 ファイルすべてを `ux0:data/TSUKIHIME-RE/assets/` にコピーします。チェックサム一覧 `tsik-assets.sha256.json` は PC に保管してください。ランチャーはこのファイルを使用しません。

個別ファイル形式も引き続き利用できます。ただし、分割パックが 1 つでも見つかると、ランチャーは 3 つすべてを必要とし、個別ファイルにはフォールバックしません。個別ファイル形式に戻すには、3 つのパックをすべて `assets/` から移動し、変換済みの個別ファイル一式を残してください。`saves/` を移動する必要はありません。

起動時には簡易チェックのみを行います。転送後にファイル全体の整合性を確認する場合は、PS Vita をドライブとしてマウントし、実際のドライブ文字に合わせて `Get-FileHash -Algorithm SHA256 -LiteralPath 'E:/data/TSUKIHIME-RE/assets/tsik-assets.001.pak'` を実行します。残りの 2 ファイルも同様に検査し、結果を一覧の `sha256` と比較してください。不一致のファイルだけを転送し直せば十分です。この形式は USB 接続の切断を防ぐものではありません。

## VPK のビルド

Linux、macOS、または Windows の WSL 環境に VitaSDK、Python 3、CMake、Ninja を用意し、リポジトリのルートで次を実行します。

```sh
python3 tools/build-vita.py --variant tsukihime540 game release
```

Windows では `py -3 tools/build-vita.py` で WSL を使ったビルドを起動するか、`./tools/build-vita.ps1` を実行することもできます。スクリプトは VitaSDK を検索し、必要に応じて指定バージョンの Rust ツールチェーンをインストールします。

リリースビルドには方正金陵 Bold が同梱され、`release/knife-vita-tsukihime-540p-jinling.vpk` のみが生成されます（タイトル ID: `KNIF00541`）。GitHub Actions の成果物 `tsukihime-vita.vpk` も金陵フォント版です。

金陵フォントは簡体字中国語のシナリオ、動的に描画するシステムテキスト、ロード中のメッセージに使われます。文字が収録されていない場合は元のフォントで表示します。日本語のテキストと、テクスチャに描き込まれた文字は変更されません。フォントファイルが見つからない、読み取れない、または空の場合は、フォントなしのリリース版を作成せずにビルドを中止します。


## 謝辞とライセンス

企画責任者の阡陌、開発の @Sprite-Lisen、テストに協力してくださった @漫宿之外 と @mamamamaaaaaa に感謝します。本プロジェクトは [AuroraWright/knife](https://github.com/AuroraWright/knife) をベースとし、[mofa-vita](https://github.com/ATSPwang618/mofa-vita) も参考にしています。上流バージョンと変更内容は [knife/UPSTREAM.txt](knife/UPSTREAM.txt) をご覧ください。

エンジンコードは [Mozilla Public License 2.0](knife/LICENSE) に基づいて公開しています。VitaSDK のライブラリおよび同梱する第三者コンポーネントの著作権・ライセンス文は [第三者ライセンス一覧](knife/vita/vendor/dependencies/licenses/) と VPK 内に収録しています。方正金陵 Bold は、本プロジェクトが取得した非商用・無償の許諾に基づき金陵版 VPK に収録しています。この許諾はフォントの著作権を移転するものではなく、他の用途を許可するものでもありません。『月姫』およびゲーム素材の権利は各権利者に帰属し、本プロジェクトはそれらの権利を主張しません。
