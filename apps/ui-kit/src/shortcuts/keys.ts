// Keystroke notation shared by the registry, the dispatcher and the help sheet.
//
// A stroke is `Modifier+...+Key`, e.g. `Mod+F`, `Alt+ArrowUp`, `Shift+N`,
// `Mod+Shift+Digit1`, `F2`, `Space`, `?`.
//
// `Mod` is the platform's command modifier. Matching accepts Ctrl or Meta on
// every platform -- the app has always treated them interchangeably
// (`e.ctrlKey || e.metaKey`) and narrowing that now would break Linux users on
// Apple keyboards -- while *display* picks the one the platform actually uses.

export const isAppleKeyboard = () => typeof navigator !== 'undefined'
    && /mac|iphone|ipad|ipod/i.test(navigator.platform || navigator.userAgent);

/** Keys matched against `event.key` verbatim. */
const NAMED_KEYS = new Set([
    'Escape', 'Enter', 'Tab', 'Backspace', 'Delete', 'Insert',
    'Home', 'End', 'PageUp', 'PageDown',
    'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight',
]);

/**
 * Keys matched against `event.code`, so they survive keyboard layouts that
 * move the character around. Only used where the physical position is what the
 * user is reaching for (the digit row, the comma and period keys with Shift),
 * never for letters -- a Dvorak typist pressing `f` means `f`.
 */
const CODE_KEY_PATTERN = /^(?:Key[A-Z]|Digit[0-9]|Numpad[0-9]|Comma|Period)$/;

const FUNCTION_KEY_PATTERN = /^F(?:[1-9]|1[0-9]|2[0-4])$/;

export interface ParsedStroke {
    /** Ctrl or Meta, whichever the platform uses. */
    mod: boolean;
    alt: boolean;
    /**
     * `true` / `false` require the state; `'any'` is for characters that only
     * exist as a shifted keypress (`?`), where demanding either would be wrong.
     */
    shift: boolean | 'any';
    key: string;
    matchBy: 'key' | 'code' | 'space';
}

/**
 * `Mod+Shift+Digit1` -> modifiers + key. The separator is also a valid key, so
 * a `+` in final position is the key itself (`+`, `Shift++`), never a split.
 */
const splitStroke = (stroke: string) => {
    const parts = stroke.split(/\+(?!$)/);
    const key = parts.pop() ?? '';
    return { modifiers: parts, key };
};

const parseCache = new Map<string, ParsedStroke>();

export const parseStroke = (stroke: string): ParsedStroke => {
    const cached = parseCache.get(stroke);
    if (cached) return cached;

    const parts = splitStroke(stroke);
    const key = parts.key;
    const modifiers = new Set(parts.modifiers);

    const isBareCharacter = key.length === 1;
    // `?`, `/`, `,` and friends: the shift state is a property of the layout,
    // not of the binding.
    const shiftIsIncidental = isBareCharacter && !/^[a-z0-9]$/i.test(key);

    const parsed: ParsedStroke = {
        mod: modifiers.has('Mod'),
        alt: modifiers.has('Alt'),
        shift: shiftIsIncidental ? 'any' : modifiers.has('Shift'),
        key: isBareCharacter ? key.toLowerCase() : key,
        matchBy: key === 'Space'
            ? 'space'
            : CODE_KEY_PATTERN.test(key) ? 'code' : 'key',
    };

    parseCache.set(stroke, parsed);
    return parsed;
};

const matchesKey = (event: KeyboardEvent, parsed: ParsedStroke) => {
    switch (parsed.matchBy) {
        case 'space':
            return event.code === 'Space' || event.key === ' ';
        case 'code':
            return event.code === parsed.key;
        default:
            break;
    }
    if (NAMED_KEYS.has(parsed.key) || FUNCTION_KEY_PATTERN.test(parsed.key)) {
        return event.key === parsed.key;
    }
    return event.key.toLowerCase() === parsed.key;
};

export const matchesStroke = (event: KeyboardEvent, stroke: string) => {
    const parsed = parseStroke(stroke);
    const hasMod = event.ctrlKey || event.metaKey;
    if (parsed.mod !== hasMod) return false;
    if (parsed.alt !== event.altKey) return false;
    if (parsed.shift !== 'any' && parsed.shift !== event.shiftKey) return false;
    return matchesKey(event, parsed);
};

const DISPLAY_NAMES: Record<string, string> = {
    ArrowUp: '↑',
    ArrowDown: '↓',
    ArrowLeft: '←',
    ArrowRight: '→',
    Escape: 'Esc',
    Delete: 'Del',
    PageUp: 'PgUp',
    PageDown: 'PgDn',
    Comma: ',',
    Period: '.',
};

const displayKey = (key: string) => {
    if (DISPLAY_NAMES[key]) return DISPLAY_NAMES[key];
    const digit = /^(?:Digit|Numpad)([0-9])$/.exec(key);
    if (digit) return digit[1];
    const letter = /^Key([A-Z])$/.exec(key);
    if (letter) return letter[1];
    return key.length === 1 ? key.toUpperCase() : key;
};

/** Modifier prefix, e.g. `Ctrl+Shift+` or `⌘⇧`. */
const formatModifiers = (modifiers: readonly string[], apple: boolean) => {
    if (modifiers.length === 0) return '';
    const rendered = modifiers.map((modifier) => {
        if (modifier === 'Mod') return apple ? '⌘' : 'Ctrl';
        if (modifier === 'Alt') return apple ? '⌥' : 'Alt';
        if (modifier === 'Shift') return apple ? '⇧' : 'Shift';
        return modifier;
    });
    return apple ? rendered.join('') : `${rendered.join('+')}+`;
};


/** `Mod+Shift+Digit1` -> `⌘⇧1` on Apple keyboards, `Ctrl+Shift+1` elsewhere. */
export const formatStroke = (stroke: string) => {
    const { modifiers, key } = splitStroke(stroke);
    return formatModifiers(modifiers, isAppleKeyboard()) + displayKey(key);
};

/**
 * Renders a definition's alternatives as one chip. Consecutive strokes that
 * share their modifiers collapse onto a single prefix, so `Mod+Shift+Digit1`
 * through `Digit4` read as `Ctrl+Shift+1/2/3/4` instead of repeating the
 * prefix four times.
 */
export const formatStrokes = (strokes: readonly string[]) => {
    const apple = isAppleKeyboard();
    const groups: { prefix: string; keys: string[] }[] = [];

    for (const stroke of strokes) {
        const { modifiers, key } = splitStroke(stroke);
        const prefix = formatModifiers(modifiers, apple);
        const last = groups[groups.length - 1];
        if (last && last.prefix === prefix) {
            last.keys.push(displayKey(key));
        } else {
            groups.push({ prefix, keys: [displayKey(key)] });
        }
    }

    return groups.map((group) => group.prefix + group.keys.join('/')).join(' / ');
};

/** Ctrl/Cmd with + - = 0: the browser's page zoom, which the app never lets through (it has its own zoom). */
export const isBrowserZoomShortcut = (event: KeyboardEvent): boolean => {
    if (!(event.ctrlKey || event.metaKey) || event.altKey) return false;
    return ['+', '-', '=', '0'].includes(event.key)
        || ['Equal', 'Minus', 'Digit0', 'NumpadAdd', 'NumpadSubtract'].includes(event.code);
};
