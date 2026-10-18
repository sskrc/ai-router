# 拡張子を長い接尾辞から引くようにした (段 W3、2026-10-18)

方針: [architecture-review-2026-10-16.md](../plan/open/architecture-review-2026-10-16.md) の段 W3 (AR-86 のうち複合拡張子)。前の段: `architecture-review-viewer-registry-2026-10-18.md`。

種別の表 (`FILE_KIND_EXTENSIONS`) とビューアの索引は、最後の 1 区切り (`extensionOf`) だけで引いていた。そのため、複合の拡張子は表の外に置いていた。

- **述語の特例**
  - `isNiftiFile` は `.nii.gz` を、`isEbookFile` は `.fb2.zip` を、`isArchiveFile` は `.tar.gz`・`.tar.bz2` を、自分で足していた。
  - `isModelFile` は、4 つの複合の拡張子と 2 つのファイル名を足していた。
  - `isGzipFile` は `.tar.gz` と `.nii.gz` を除いていた。
- **索引の特例**
  - NIfTI のビューアは `gz` を宣言し、gzip の test が除くことに頼っていた。
  - ebook は `zip` を宣言していた。
  - Netron は `data`・`json`・`bin` を宣言していた。そのため、どの `.json`・`.bin`・`.zip` を開いても、余分な test が走った。
- `.nii.gz` の 1 つのために、4 か所 (2 つの述語・登録表の行・登録表の試験の固定値) を直していた。

## 変えたこと

- **種別の表に複合の拡張子を置く**: `nii.gz`・`fb2.zip`・`tar.gz`・`onnx.data`・`ort.onnx`・`safetensors.index.json`・`bin.index.json`。
  - 名前の種別は「表にある最も長い接尾辞」の種別である (`kindsOf`)。`brain.nii.gz` は NIfTI で gzip ではない。`notes.txt.gz` は gzip である。
  - そのため、複合の拡張子の行は、自分の種別を全部書く。チェックポイントの索引 (`*.safetensors.index.json`) は、`model` と `text` の両方に置いた。
  - 接尾辞は `suffixesOf` が長い順に返す (`nii.gz`、`gz`)。
- **ファイル名で決まる種別は別の表**にした (`FILE_NAME_KINDS`)。`pytorch_model.bin` は `model` と `binary`、`serialized_exported_program.json` は `model` と `text` である。名前の表は、接尾辞より先に見る。
- **述語の特例を消した**: `isNiftiFile`・`isEbookFile`・`isArchiveFile`・`isModelFile`・`isGzipFile` は、どれも表を引く 1 行になった。
- **ビューアの索引** (`findViewer`) も同じ規則で引く。
  - 先に、ファイル名を宣言した行に聞く (`fileNames`)。次に、接尾辞を長い順に、それを宣言した行に聞く。同じ接尾辞の中では登録表の順である。最初に test が通った行が取る。
  - NIfTI・ebook・Netron の行は、種別から宣言するだけになった (`fromKinds`・`fileNamesOfKinds`)。`gz`・`zip`・`data`・`json`・`bin` の特例は消えた。
  - `extensions` を必須にした (宣言しない行は無かった)。宣言しない行を全部のファイルで聞く経路 (`UNINDEXABLE_VIEWERS`) と、拡張子ごとの候補のキャッシュを消した。

## 確かめたこと

- tsc・eslint・vitest (197 ファイル・1,820 件) が通った。
- 足した試験:
  - 接尾辞の並び (`dir/brain.NII.gz` → `nii.gz`、`gz`)
  - 最も長い接尾辞の種別 (`nii.gz`・`txt.gz`・`tar.gz`・`fb2.zip`)
  - 複合の拡張子の行は種別を全部持つ (索引の JSON は `text` でもある)
  - ファイル名で決まる種別
  - 索引: `book.fb2.zip` は ebook で `photos.zip` は ebook でない。`pytorch_model.bin` は Netron で `firmware.bin` は Netron でない。`package.json` を Netron に聞かない
- 登録表の試験の「同じ拡張子を宣言するビューア」の固定値から、`gz: nifti > gzip` が消えた。
- 画面の比較 (e2e): NIfTI (`.nii.gz` と `.nii`)・gzip の中の画像・テキスト・バイナリ・FB2・Netron・アーカイブ・エクスプローラの 10 場面で、前の版と差は 0 だった。
