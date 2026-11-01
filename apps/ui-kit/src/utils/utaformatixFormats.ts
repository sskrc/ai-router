import { extensionOf } from './fileExtensions';

/** The formats UtaFormatix reads and writes. */
export type SupportedFormat = 'mid' | 'vsqx' | 'vpr' | 'ust' | 'ustx' | 'ccs' | 'svp' | 's5p' | 'xml' | 'musicxml' | 'mxl' | 'dv' | 'vsq' | 'ppsf' | 'tssln' | 'ufdata';

/**
 * Which file extensions UtaFormatix reads, and as what. The conversion menu
 * and the service both read this one table: the menu used to keep its own
 * list, which lacked `mxl`, so a compressed MusicXML score the service reads
 * was offered no conversion (AR-82). Kept apart from the service so the menu
 * does not load the converter itself.
 */
const UTAFORMATIX_INPUTS = {
    mid: 'mid',
    midi: 'mid',
    vsqx: 'vsqx',
    vpr: 'vpr',
    vsq: 'vsq',
    ust: 'ust',
    ustx: 'ustx',
    ccs: 'ccs',
    xml: 'musicxml',
    musicxml: 'musicxml',
    mxl: 'mxl',
    svp: 'svp',
    s5p: 's5p',
    dv: 'dv',
    ppsf: 'ppsf',
    tssln: 'tssln',
    ufdata: 'ufdata',
} as const satisfies Record<string, SupportedFormat>;

/** The format UtaFormatix reads `name` as, or null when it does not read it. */
export const utaformatixInputFormat = (name: string): SupportedFormat | null => {
    const extension = extensionOf(name);
    return Object.hasOwn(UTAFORMATIX_INPUTS, extension)
        ? UTAFORMATIX_INPUTS[extension as keyof typeof UTAFORMATIX_INPUTS]
        : null;
};

/**
 * The picture of each format's application, under `/utaformatix-icons/`: the
 * file list's icon for a project file and the conversion dialog's output
 * formats both use it.
 */
const UTAFORMATIX_ICONS: Partial<Record<SupportedFormat, string>> = {
    vsqx: 'vocaloid4.png',
    vpr: 'vocaloid5.png',
    vsq: 'vocaloid2.png',
    svp: 'svr2.png',
    s5p: 'svr1.png',
    ust: 'utau.png',
    ustx: 'openutau.png',
    dv: 'dv.png',
    mid: 'midi.png',
    ufdata: 'ufdata.png',
    ccs: 'cevio.png',
    tssln: 'voisona.png',
};

/** The application's picture for `format`, or null when there is none. */
export const utaformatixIcon = (format: SupportedFormat): string | null => {
    const icon = UTAFORMATIX_ICONS[format];
    return icon ? `/utaformatix-icons/${icon}` : null;
};
