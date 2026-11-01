/**
 * Extension → file-kind table. The single source of truth for "what is this
 * file", replacing 80-odd hand-written predicates that each re-implemented
 * `name.split('.').pop()?.toLowerCase()`.
 *
 * `utils/fileUtils.ts` still exports the `isXxxFile` names every caller uses;
 * they are one-liners over this table now. Keeping the table separate buys
 * three things the copies could not:
 *
 * - one definition of what "the extension" means (see `extensionOf`),
 * - O(1) lookup through a reverse index instead of a scan per predicate,
 * - the ability to ask which kinds claim an extension, which is what makes
 *   viewer-registry conflicts detectable at all.
 *
 * A row may hold a compound suffix (`nii.gz`, `tar.gz`): a name belongs to
 * the kinds of its longest suffix the table knows, so `brain.nii.gz` is a
 * NIfTI volume and not a gzipped file, and `notes.txt.gz` is gzip
 * (architecture-review-viewer-extensions-2026-10-18.md). A compound suffix
 * therefore names every kind it has (the checkpoint indexes are text too).
 * Kinds a file name decides whole (`pytorch_model.bin`) are in
 * `FILE_NAME_KINDS`. These used to be explicit checks and exclusions in
 * fileUtils.ts, repeated in the viewer registry (`.nii.gz` alone was handled
 * in four places).
 */

/** The last path segment of `name`, lowercased. */
export const basenameOf = (name: string): string => (name.split('/').pop() ?? '').toLowerCase();

/**
 * Every dot-suffix of the name, longest first: `brain.nii.gz` gives `nii.gz`
 * and `gz`. Empty when the name has no dot (`.htaccess` gives `htaccess`).
 */
export const suffixesOf = (name: string): string[] => {
    const parts = basenameOf(name).split('.');
    const suffixes: string[] = [];
    for (let index = 1; index < parts.length; index++) suffixes.push(parts.slice(index).join('.'));
    return suffixes;
};

/**
 * The extension, lowercased, or `''` when the name has no dot at all.
 *
 * A name with no dot has no extension: a file called `png` is not an image.
 * A *leading* dot still counts, because `.htaccess` genuinely is one of the
 * text extensions in the table below.
 */
export const extensionOf = (name: string): string => {
    if (!name || !name.includes('.')) return '';
    return name.split('.').pop()?.toLowerCase() ?? '';
};

export const FILE_KIND_EXTENSIONS = {
    text: [
        'txt', 'md', 'rs', 'py', 'js', 'ts', 'tsx', 'jsx', 'json', 'yml', 'yaml', 'toml', 'sh',
        'css', 'html', 'htm', 'mhtml', 'go', 'rb', 'c', 'cpp', 'cc', 'h', 'hpp', 'sql',
        'xml', 'csv', 'ino', 'log', 'php', 'tlh', 'vbs', 'bat', 'vsh', 'cmd', 'ini', 'htaccess',
        'ps1', 'config', 'ahk', 'kt', 'user', 'list', 'cs', 'asm', 'dat', 'java', 'vb', 'xsd',
        'diff', 'patch', 'tex', 'json5', 'cfg', 'unity', 'prefab', 'anim', 'controller',
        'spriteatlas', 'physicmaterial', 'rendertexture', 'mat', 'asset', 'meta', 'shader',
        'frag', 'fx', 'fxh', 'cginc', 'hdrpterraintoolshader', 'urpterraintoolshader',
        'compute', 'bval', 'bvec', 'cube', 'qml', 'xib', 'storyboard', 'ui', 'dialog',
        'traceevents', 'dwi', 'osu', 'prototxt', 'pbtxt', 'param', 'params', 'tnnproto',
        'jsonl', 'ndjson', 'dot', 'gv', 'adoc', 'asciidoc', 'srt', 'vtt', 'ass', 'ssa', 'lrc',
        'mmd', 'puml', 'plantuml', 'pu',
        // Markdown's other suffixes and Toon: text the editor already highlighted.
        'markdown', 'mdown', 'mkd', 'mkdn', 'toon',
        // Model checkpoints' indexes: JSON, which their longer suffix would
        // otherwise hide (a name has only its longest suffix's kinds).
        'safetensors.index.json', 'bin.index.json',
    ],
    eps: ['eps'],
    torrent: ['torrent'],
    epub: ['epub'],
    gpx: ['gpx'],
    kml: ['kml'],
    kmz: ['kmz'],
    geoJson: ['geojson', 'topojson'],
    shapefile: ['shp'],
    fit: ['fit'],
    image: [
        'ani', 'apng', 'arw', 'avif', 'bmp', 'cr2', 'cr3', 'cur', 'dds', 'dng', 'eps', 'exr', 'gif',
        'hdr', 'heic', 'heif', 'icns', 'ico', 'j2c', 'j2k', 'jfif', 'jp2', 'jpc', 'jpeg', 'jpg',
        'jxr', 'jxl', 'ktx', 'ktx2', 'nef', 'orf', 'pam', 'pbm', 'pgm', 'png', 'pnm', 'ppm',
        'psb', 'psd', 'raf', 'rw2', 'svg', 'tga', 'tif', 'tiff', 'webp', 'xbm', 'xcf', 'xpm',
    ],
    // Formats whose EXIF Orientation tag can be rewritten via exiftool — keep in sync
    // with the rows marked `rotate()` in RAG-System's backend (core/src/media_types.rs).
    exifRotatableImage: ['jpg', 'jpeg', 'tif', 'tiff', 'webp', 'png', 'heic', 'heif'],
    xbm: ['xbm'],
    xpm: ['xpm'],
    dds: ['dds'],
    tga: ['tga'],
    // HEIC and HEIF: the browser cannot draw them, the server makes a high-quality rendering.
    heic: ['heic', 'heif'],
    ani: ['ani'],
    browserViewableImage: ['jpg', 'jpeg', 'jfif', 'png', 'gif', 'webp', 'bmp', 'svg'],
    audio: [
        'aa', 'aac', 'aax', 'ac3', 'aif', 'aifc', 'aiff', 'alac', 'amr', 'ape', 'au', 'caf',
        'dff', 'dsd', 'dsf', 'dts', 'dtshd', 'eac3', 'f32', 'f64', 'flac', 'gsm', 'it', 'm4a',
        'm4b', 'm4p', 'mka', 'mlp', 'mod', 'mp1', 'mp2', 'mp3', 'mpa', 'mpc', 'oga', 'ogg',
        'oma', 'opus', 'ra', 'ram', 'raw', 'rmi', 's3m', 'shn', 'snd', 'spx', 'tak', 'tta',
        'voc', 'vqf', 'w64', 'wav', 'weba', 'wma', 'wv', 'xm',
    ],
    browserPlayableAudio: ['mp3', 'wav', 'ogg', 'm4a', 'flac', 'aac'],
    video: [
        '264', '265', '3g2', '3gp', '3gpp', 'amv', 'asf', 'av1', 'avchd', 'avi', 'bik', 'dav',
        'divx', 'dv', 'dvr-ms', 'evo', 'f4v', 'flc', 'fli', 'flv', 'gifv', 'h264', 'h265',
        'hevc', 'm1v', 'm2t', 'm2ts', 'm2v', 'm4v', 'mjpeg', 'mjpg', 'mkv', 'mk3d', 'mov',
        'mp4', 'mpe', 'mpeg', 'mpg', 'mpv', 'mts', 'mxf', 'nut', 'nsv', 'ogm', 'ogv', 'qt',
        'rm', 'rmvb', 'roq', 'smk', 'swf', 'tod', 'trp', 'ts', 'vob', 'vro', 'webm', 'wm',
        'wmv', 'wtv', 'xvid', 'y4m', 'yuv',
    ],
    midi: ['mid', 'midi'],
    musicXml: ['xml', 'musicxml', 'mxl'],
    // A score in ABC notation (the music engines' scores). `.abc` is also
    // Alembic, a binary 3D scene format nothing here reads: the content tells
    // (Registry `sniff`, `abcScore/abcSniff.ts`).
    abcScore: ['abc'],
    vocaloid: [
        'vsqx', 'vpr', 'vsq', 'ust', 'ustx', 'ccs', 'svp', 's5p', 'dv', 'ppsf', 'tssln',
        'ufdata',
    ],
    // Voice-synthesis projects: A.I.VOICE, A.I.VOICE 2, VOICEVOX, AivisSpeech.
    // None of these is shared with another format.
    voiceProject: ['aieproj', 'aieprojx', 'vvproj', 'aisp'],
    // CeVIO's talk: `.ccs` is also a CeVIO song (`vocaloid`), which the
    // content tells (Registry `sniff`); `.ccst` is a talk track.
    cevioTalk: ['ccs', 'ccst'],
    potentiallyRom: ['bin', 'iso', 'img'],
    psd: ['psd', 'psb'],
    xcf: ['xcf'],
    threeD: [
        'glb', 'gltf', 'obj', 'fbx', 'stl', 'ply', '3ds', '3mf', 'usdz', 'x3d', 'dae', 'pcd',
        'xyz', 'vtk', 'wrl', 'vrm',
    ],
    ipynb: ['ipynb'],
    url: ['url'],
    x3d: ['x3d'],
    gCode: ['gcode', 'gc', 'nc', 'ngc'],
    sqlite: ['db', 'sqlite', 'sqlite3'],
    virtualDisk: ['img', 'iso', 'vhd', 'vmdk', 'vdi', 'qcow2'],
    // Windows executables whose embedded icon is rendered by the thumbnail API
    // (see backend common/pe_icon.rs). Kept in sync with THUMBNAIL_EXECUTABLE_EXTENSIONS.
    executableIcon: ['exe'],
    binary: ['bin', 'out', 'exe', 'so', 'dll', 'pyc', 'o', 'obj', 'elf', 'dat', 'class', 'hex'],
    dicom: ['dcm'],
    netpbm: ['pbm', 'pgm', 'ppm', 'pnm'],
    unity: [
        'unity', 'prefab', 'anim', 'controller', 'spriteatlas', 'physicmaterial',
        'rendertexture', 'mat', 'asset', 'meta', 'shader', 'frag', 'fx', 'fxh', 'cginc',
        'hdrpterraintoolshader', 'urpterraintoolshader', 'compute',
    ],
    shader: [
        'shader', 'frag', 'fx', 'fxh', 'cginc', 'hdrpterraintoolshader', 'urpterraintoolshader',
        'compute',
    ],
    wasm: ['wasm'],
    drawio: ['drawio'],
    font: ['woff', 'woff2', 'otf', 'ttf', 'ttc', 'fon'],
    vector: ['bval', 'bvec'],
    volume: ['cube'],
    cad: ['stp', 'step'],
    ui: ['qml', 'xib', 'storyboard', 'ui', 'dialog'],
    trace: ['traceevents'],
    dwi: ['dwi'],
    osu: ['osu'],
    pmx: ['pmx', 'pmd'],
    vmd: ['vmd'],
    vpd: ['vpd'],
    scratch: ['sb3', 'sb2', 'sb'],
    comicArchive: ['cbz', 'cbr', 'cb7'],
    subtitle: ['srt', 'vtt', 'ass', 'ssa', 'lrc'],
    // Formats that are ZIP containers with an embedded flattened preview image
    // (Krita, OpenRaster, iWork, Sketch, Adobe XD, Procreate), plus Clip Studio
    // (.clip embeds a PNG thumbnail in its binary body).
    embeddedPreview: ['kra', 'ora', 'clip', 'pages', 'numbers', 'key', 'sketch', 'xd', 'procreate'],
    swf: ['swf'],
    // Module / tracker formats decodable by libopenmpt (chiptune3)
    trackerAudio: [
        'mod', 'xm', 's3m', 'it', 'mptm', 'mtm', 'med', 'okt', 'ult', '669', 'far', 'stm',
        'dsm', 'gdm', 'imf', 'mt2', 'psm', 'ptm', 'umx', 'dbm', 'digi', 'nst', 'wow', 'amf',
        'ams', 'dmf', 'j2b',
    ],
    email: ['eml', 'mbox'],
    calendar: ['ics'],
    vCard: ['vcf', 'vcard'],
    certificate: ['pem', 'crt', 'cer', 'der', 'csr'],
    parquet: ['parquet'],
    vox: ['vox'],
    dxf: ['dxf'],
    // Adobe Illustrator files are PDF-compatible in most modern versions
    ai: ['ai'],
    playlist: ['m3u', 'm3u8', 'pls', 'cue'],
    // MHTML web archives (multipart/related MIME)
    mhtml: ['mht', 'mhtml'],
    // Outlook messages (CFB container)
    msg: ['msg'],
    excalidraw: ['excalidraw'],
    plist: ['plist'],
    har: ['har'],
    djvu: ['djvu', 'djv'],
    // MPEG-TS / FLV containers playable through mpegts.js (MSE remux).
    // Plain .ts stays TypeScript.
    mpegTsVideo: ['m2ts', 'mts', 'flv'],
    // Vensim system dynamics model (text). Note: .mdl is also used by some binary
    // game model formats; the viewer sniffs the content and falls back to raw text.
    vensimModel: ['mdl'],
    // GDSII IC layout stream
    gds: ['gds', 'gds2', 'gdsii'],
    // xschem schematic / symbol (text)
    xschem: ['sch', 'sym'],
    // KiCad files whose extension belongs to KiCad alone.
    kicad: ['kicad_pcb', 'kicad_sch', 'kicad_sym', 'kicad_mod', 'kicad_pro', 'kicad_prl'],
    // Extensions several EDA tools share (xschem / KiCad new + legacy / other
    // netlists). The viewer registry's sniffs read the head and pick the viewer;
    // a file none of them takes opens as text.
    edaSchematic: ['sch', 'sym', 'lib', 'net', 'brd', 'lbr'],
    // Value Change Dump: the waveform every Verilog / VHDL simulator writes.
    vcd: ['vcd'],
    // Atomic coordinates. `.pdb` is also a Microsoft debug-symbol file and the
    // viewer sniffs for that; `.xyz` stays with the point clouds in `threeD`.
    molecule: ['pdb', 'ent', 'cif', 'mmcif', 'sdf', 'mol', 'mol2', 'pqr', 'gro'],
    // Nucleotide / protein sequences and GenBank flat files.
    bioSequence: [
        'fasta', 'fa', 'fna', 'faa', 'ffn', 'frn', 'fas', 'fastq', 'fq', 'gb', 'gbk', 'genbank',
    ],
    // Astronomy images and tables. Not `.fit`, which is Garmin FIT above.
    fits: ['fits', 'fts'],
    // NIfTI brain volumes, also gzipped (the viewer inflates them itself).
    nifti: ['nii', 'nii.gz'],
    // Touchstone S-parameters: `.sNp` for N ports. Not `.s5p`, which is a
    // Synthesizer V project in `vocaloid` above.
    touchstone: ['s1p', 's2p', 's3p', 's4p', 's6p', 's7p', 's8p', 'snp'],
    // Packet captures (libpcap / pcapng).
    pcap: ['pcap', 'pcapng', 'cap'],
    // European Data Format biosignals. `.bdf` is also a bitmap font; the
    // viewer sniffs for that.
    edf: ['edf', 'bdf'],
    pdf: ['pdf'],
    office: [
        'doc', 'docx', 'docm', 'dotx', 'dotm',
        'xls', 'xlsx', 'xlsm', 'xltx', 'xltm', 'xlsb',
        'ppt', 'pptx', 'pptm', 'potx', 'potm', 'ppsx',
        'odt', 'ods', 'odp', 'odf', 'odg', 'ott', 'ots', 'otp',
        'fodt', 'fods', 'fodp', 'pps',
        'vsd', 'vsdx', 'wpd',
        'rtf', 'csv',
    ],
    ebook: ['mobi', 'azw', 'azw3', 'fb2', 'fbz', 'fb2.zip'],
    // Machine-learning model formats Netron can open. The exact file names
    // (`pytorch_model.bin`) are in FILE_NAME_KINDS.
    model: [
        'onnx.data', 'ort.onnx',                       // ONNX external data / ONNX Runtime
        'safetensors.index.json', 'bin.index.json',    // sharded checkpoints' indexes
        'onnx',                                        // ONNX
        'onn', 'onnxtxt', 'ort',                       // ONNX / ONNX Runtime
        'tflite', 'lite', 'tfl',                       // TensorFlow Lite
        'caffemodel', 'prototxt',                      // Caffe
        'h5', 'hd5', 'hdf5', 'keras',                  // Keras
        'weights',                                     // Darknet
        'pdmodel', 'pdiparams', 'pdparams', 'pdopt', 'paddle',  // PaddlePaddle
        'param',                                       // ncnn (generic 'bin' deliberately absent)
        'mnn',                                         // MNN
        'mlmodel', 'mlpackage',                        // Core ML
        'rknn',                                        // RKNN
        'params',                                      // MXNet
        'mindir', 'ms',                                // MindSpore Lite
        'tnnproto', 'tnnmodel',                        // TNN
        'nn',                                          // Barracuda
        'tmfile',                                      // Tengine
        'pb', 'pbtxt', 'meta', 'graphdef', 'pbmm',     // TensorFlow
        'trt', 'trtmodel', 'engine', 'plan',           // TensorRT
        'uff',                                         // UFF
        'safetensors',                                 // Safetensors
        'gguf',                                        // GGUF
        'pt', 'pth', 'ptl', 'pt2', 'pte', 'ckpt', 'chkpt', 'tckpt',  // PyTorch
        'pkl', 'pickle', 'joblib',                     // Pickle / scikit-learn
        'npy', 'npz',                                  // NumPy
        'dlc', 'om', 'xmodel', 'kmodel', 'armnn',
        'mar',                                         // MXNet Model Archive
    ],
    // `.tar.gz` is an archive, not a single gzipped file.
    archive: ['zip', 'tar', 'tgz', 'tar.gz', 'ace', 'lzh', 'lha', 'rar', '7z', 'cab', 'tbz2', 'bz2', 'osz'],
    // A single gzipped file (`.svgz` too); a compound suffix with a kind of its
    // own (`.tar.gz`, `.nii.gz`) is that kind instead.
    gzip: ['gz', 'svgz'],
} as const satisfies Record<string, readonly string[]>;

export type FileKind = keyof typeof FILE_KIND_EXTENSIONS;

export const FILE_KINDS = Object.keys(FILE_KIND_EXTENSIONS) as FileKind[];

/**
 * Extensions the server may make a thumbnail for: `may_have_thumbnail` in
 * RAG-System's backend (`core/src/media_types.rs`), the rows of its format table that are
 * images, videos, audio, 3D models or Windows executables (and `.ts`, which
 * its first bytes can make a video). For anything else the thumbnail API
 * answers 415, so asking is a wasted request and a console error every time.
 *
 * A copy rather than a request, so the list and grid need not wait before
 * drawing, and shared pages behave the same. RAG-System's web app holds the list
 * to that Rust source (its `serverThumbnailExtensions.test.ts`) and fails when
 * the two drift apart: the kit itself reads no Rust of RAG-System.
 */
export const SERVER_THUMBNAIL_EXTENSIONS: ReadonlySet<string> = new Set([
    '264', '265', '3ds', '3g2', '3gp', '3gpp', '3mf', 'aa', 'aac', 'aax', 'ac3', 'aif', 'aifc',
    'aiff', 'alac', 'amr', 'amv', 'ani', 'ape', 'apng', 'arw', 'asf', 'au', 'av1', 'avchd', 'avi', 'avif',
    'bik', 'bmp', 'caf', 'cin', 'cr2', 'cr3', 'cur', 'dae', 'dav', 'dds', 'dff', 'dib', 'divx',
    'dng', 'dpx', 'dsd', 'dsf', 'dts', 'dtshd', 'dv', 'dvr-ms', 'eac3', 'evo', 'exe', 'exr', 'f32',
    'f4v', 'f64', 'farbfeld', 'fbx', 'ff', 'flac', 'flc', 'fli', 'flv', 'gif', 'gifv', 'glb',
    'gltf', 'gsm', 'h264', 'h265', 'hdr', 'heic', 'heif', 'hevc', 'icns', 'ico', 'it', 'j2c',
    'j2k', 'jfif', 'jp2', 'jpc', 'jpeg', 'jpg', 'jxl', 'jxr', 'ktx', 'ktx2', 'm1v', 'm2t', 'm2ts',
    'm2v', 'm4a', 'm4b', 'm4p', 'm4v', 'mjpeg', 'mjpg', 'mk3d', 'mka', 'mkv', 'mlp', 'mng', 'mod',
    'mov', 'mp1', 'mp2', 'mp3', 'mp4', 'mpa', 'mpc', 'mpe', 'mpeg', 'mpg', 'mpv', 'mts', 'mxf',
    'nef', 'nsv', 'nut', 'obj', 'oga', 'ogg', 'ogm', 'ogv', 'oma', 'opus', 'orf', 'pam', 'pbm',
    'pcx', 'pfm', 'pgm', 'pic', 'pict', 'ply', 'png', 'pnm', 'ppm', 'psb', 'psd', 'qoi', 'qt',
    'ra', 'raf', 'ram', 'ras', 'raw', 'rgb', 'rgba', 'rm', 'rmi', 'rmvb', 'roq', 'rw2', 's3m',
    'sgi', 'shn', 'smk', 'snd', 'spx', 'sr', 'stl', 'svg', 'swf', 'tak', 'tga', 'tif', 'tiff',
    'tod', 'trp', 'ts', 'tta', 'usdz', 'vob', 'voc', 'vqf', 'vro', 'w64', 'wav', 'weba', 'webm',
    'webp', 'wm', 'wma', 'wmv', 'wtv', 'wv', 'x3d', 'xbm', 'xcf', 'xm', 'xpm', 'xvid', 'y4m',
    'yuv',
]);

/** Kinds a file's whole name decides, whatever its suffix. */
export const FILE_NAME_KINDS: Readonly<Record<string, readonly FileKind[]>> = {
    'pytorch_model.bin': ['model', 'binary'],
    'serialized_exported_program.json': ['model', 'text'],
};

/** Reverse index, built once: extension → every kind that claims it. */
const KINDS_BY_EXTENSION: ReadonlyMap<string, ReadonlySet<FileKind>> = (() => {
    const index = new Map<string, Set<FileKind>>();
    for (const kind of FILE_KINDS) {
        for (const extension of FILE_KIND_EXTENSIONS[kind]) {
            const existing = index.get(extension);
            if (existing) existing.add(kind);
            else index.set(extension, new Set([kind]));
        }
    }
    return index;
})();

const NO_KINDS: ReadonlySet<FileKind> = new Set();

const KINDS_BY_NAME: ReadonlyMap<string, ReadonlySet<FileKind>> = new Map(
    Object.entries(FILE_NAME_KINDS).map(([name, kinds]) => [name, new Set(kinds)]),
);

/**
 * Every kind of this name: its whole name's (`FILE_NAME_KINDS`), else its
 * longest suffix's that the table knows.
 */
export const kindsOf = (name: string): ReadonlySet<FileKind> => {
    const named = KINDS_BY_NAME.get(basenameOf(name));
    if (named) return named;
    for (const suffix of suffixesOf(name)) {
        const kinds = KINDS_BY_EXTENSION.get(suffix);
        if (kinds) return kinds;
    }
    return NO_KINDS;
};

/** Whether this name belongs to `kind` (`kindsOf`). */
export const hasKind = (name: string, kind: FileKind): boolean => kindsOf(name).has(kind);

/** Whether this name belongs to any of `kinds` (`kindsOf`). */
export const hasAnyKind = (name: string, kinds: readonly FileKind[]): boolean => {
    const claimed = kindsOf(name);
    return kinds.some((kind) => claimed.has(kind));
};
