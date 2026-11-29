# リポジトリの作業規約

運用プロファイル: hanayuki-personal

Kinejolt は After Effects と Premiere Pro 向けの画面変調エフェクトです。描画と時間変化の仕様は対象の Issue と利用者向け文書に従います。

- 描画と設定の共通処理は Adobe SDK から分離し、SDK と GPU の接続はホスト側に置く。
- 表示名の言語や表示順と分離して、保存用のパラメーター ID と選択肢の値を維持する。
- Rust の変更は整形、Clippy、テストで検証する。Adobe 接続の変更では Windows と macOS のビルドおよび生成物を確認する。Adobe ホストで確認した事実はビルドや CI と区別して記録する。
- `Cargo.lock` をコミットする。Adobe SDK 本体や秘密情報を含めない。
- 初期化コミットの後、`main` は唯一の長期ブランチかつ PR 経由ブランチとする。作業ブランチにコミットし、Draft PR から確認する。
