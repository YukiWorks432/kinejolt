# Kinejolt

After Effects と Premiere Pro で、画面の移動・回転・拡縮、色収差、ぼかし、露出をまとめて調整するネイティブエフェクトです。共通の強さをキーフレームで動かして、曲のキメに合わせた演出を作れます。

## 使い方

エフェクトの一覧で **Kinejolt** を検索し、クリップ、レイヤー、または調整レイヤーに適用します。調整レイヤーを使うと、下にある画面を合成してから効果がかかります。

1. **プリセット**を選ぶか、**手動**のまま、使う効果のスイッチをオンにします。
2. **強さ**にキーフレームを設定します。0% では元の画面を保持し、100% では各効果に設定した強さまで変化します。
3. 必要に応じて**速度**を 0.5〜8 Hz に、イベントの**持続時間**を周期の 5〜100% に設定します。同じ時刻とシードには同じ結果が対応します。

### 時間モードと効果

| モード | 動き |
| --- | --- |
| ウィグル（Wiggle） | 滑らかに揺れます。オクターブ数を増やすと細かな揺れが加わります。 |
| バースト（Burst） | イベントの開始後に立ち上がり、減衰して元に戻ります。 |
| 保持（Hold） | 各イベントの値を持続時間中に保持します。 |
| スパイク（Spike） | 短いピークから減衰します。 |
| 静止（Static） | 設定した変形を時間によらず適用します。 |

スライド、回転、拡縮、色収差、ぼかし、露出を組み合わせられます。同期率を上げると各効果が同時に発生し、100% で発生時刻が揃います。0% では各効果の速度倍率とシードのオフセットで個別に変化します。

**色収差**では、**RGB 別拡縮**、**RGB 別移動**、**スライドに追従**を組み合わせられます。拡縮は独立した中心から色ごとに倍率を設定し、移動は指定した方向に色ごとにずらします。追従による色ずれはスライドの速度に応じて生じ、動きが止まるとゼロに戻ります。

画面外を参照したときの処理は、鏡面反復、反復、端の延長、透明の4種類です。鏡面反復と反復では、継ぎ目の近くにかけるぼかしの強さと範囲を個別に調整できます。

プリセットは手持ち、パンチ、ベースヒット、RGB グリッチ、フィルムの揺れ、地震、微振動、レンズの色収差、ドリームパルス、ストロボの10種類です。プリセット使用中も共通の**強さ**でかかり具合を調整できます。

### ビルドと配置

対象は After Effects 27 と Premiere Pro 27 です。Windows x64 は CPU と対応 NVIDIA デバイスでの CUDA、macOS 15 以降の Apple Silicon は CPU を対象にしています。macOS の検証はビルド、テストとバンドル検査までです。

リポジトリのルートで実行します。Rust のツールチェーンは rust-toolchain.toml で指定します。梱包に Python 3 を使用します。

**Windows x64** では Visual Studio の C++ ビルドツールと Windows SDK を使用します。CUDA カーネルのコンパイルには NVIDIA の NVRTC 12.8.93 を使います。

```powershell
python -m pip install --only-binary=:all: --no-deps nvidia-cuda-nvrtc-cu12==12.8.93
cargo build --locked --release -p kinejolt-adobe --features cuda
python scripts/package.py
```

**Apple Silicon** では Xcode Command Line Tools が必要です。

```sh
MACOSX_DEPLOYMENT_TARGET=15.0 cargo build --locked --release -p kinejolt-adobe
python3 scripts/package.py
```

梱包すると dist に Kinejolt.aex または Kinejolt.plugin ができます。Adobe アプリを終了し、成果物を共有の MediaCore プラグインフォルダーへ配置してから起動します。

- Windows の既定パスは C:\Program Files\Adobe\Common\Plug-ins\7.0\MediaCore です。
- macOS の既定パスは /Library/Application Support/Adobe/Common/Plug-ins/7.0/MediaCore です。ビルドしたバンドルにはローカル検査用のアドホック署名が付きます。

## ライセンス

[MIT](LICENSE-MIT) と [Apache License 2.0](LICENSE-APACHE) のうち、どちらかを選べます。
