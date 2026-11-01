// The single definition table for app-wide keyboard shortcuts.
//
// Everything the dispatcher, the help sheet and the conflict check know about a
// shortcut lives here; components only supply the behaviour, keyed by `id`.
// Adding a binding means adding one row to `SHORTCUT_DEFINITIONS` and one
// `useShortcuts` entry in the component that owns the action.

export type ShortcutScopeName =
    | 'app'
    | 'explorer'
    | 'preview'
    | 'player'
    | 'modal';

/**
 * Scopes are consulted from the highest priority downwards. An *exclusive*
 * scope (see `useShortcutScope`) stops the walk, which is what replaces the
 * hand-written `if (fullPreviewFile) return;` guards each listener used to
 * carry.
 */
export const SCOPE_PRIORITY: Record<ShortcutScopeName, number> = {
    app: 0,
    explorer: 10,
    preview: 20,
    player: 30,
    modal: 40,
};

export interface ShortcutGroup {
    id: string;
    titleKey: string;
    fallback: string;
}

export const SHORTCUT_GROUPS: ShortcutGroup[] = [
    { id: 'global', titleKey: 'shortcuts.groups.global', fallback: '全体' },
    { id: 'explorerNav', titleKey: 'shortcuts.groups.explorerNav', fallback: 'ファイル一覧の移動' },
    { id: 'explorerAction', titleKey: 'shortcuts.groups.explorerAction', fallback: 'ファイル操作' },
    { id: 'explorerView', titleKey: 'shortcuts.groups.explorerView', fallback: '表示' },
    { id: 'preview', titleKey: 'shortcuts.groups.preview', fallback: 'プレビュー' },
    { id: 'player', titleKey: 'shortcuts.groups.player', fallback: 'メディア再生' },
];

export interface ShortcutDefinition {
    id: string;
    scope: ShortcutScopeName;
    group: string;
    /** Any of these strokes fires the shortcut. See `keys.ts` for the notation. */
    keys: string[];
    labelKey: string;
    fallback: string;
    /**
     * `bubble` (the default) lets a focused widget -- Monaco, a media player,
     * the file grid -- handle the key first and call `preventDefault`.
     * `capture` runs before them, and is reserved for keys that must win no
     * matter what has focus (Escape, and Ctrl+L over Monaco's line selection).
     */
    phase?: 'bubble' | 'capture';
    /**
     * How much focus the binding tolerates:
     * - `idle` (default): only when nothing focusable claims the key.
     * - `controls`: also when a button, slider or media player has focus --
     *   but never while text is being typed. Single-letter bindings want this,
     *   otherwise clicking a toolbar button silently disarms them.
     * - `always`: even mid-sentence. For chords and Escape only.
     */
    whenFocused?: 'idle' | 'controls' | 'always';
    /** Auto-repeat while the key is held. Off by default: toggles fire once. */
    repeatable?: boolean;
    /** Default `true`. Turn off for keys that should keep their native effect. */
    preventDefault?: boolean;
    /** Default `false`. Only for keys that must not reach anything else. */
    stopPropagation?: boolean;
    /**
     * Documented here but implemented elsewhere (the file grid's own
     * `onKeyDown`, `mediaShortcuts.ts`). The dispatcher never fires these; they
     * exist so the help sheet is complete and the conflict check can see them.
     */
    reference?: boolean;
    /** Shown in the help sheet instead of `keys`, for rows that merge aliases. */
    helpKeys?: string[];
    /** Kept out of the help sheet, e.g. the other half of a merged row. */
    hidden?: boolean;
}

export const SHORTCUT_DEFINITIONS: ShortcutDefinition[] = [
    // ---- app -------------------------------------------------------------
    {
        id: 'app.shortcutHelp',
        scope: 'app',
        group: 'global',
        keys: ['?'],
        labelKey: 'shortcuts.keys.shortcutHelp',
        fallback: 'ショートカット一覧を表示',
    },

    // ---- modal -----------------------------------------------------------
    {
        id: 'modal.close',
        scope: 'modal',
        group: 'global',
        keys: ['Escape'],
        labelKey: 'shortcuts.keys.modalClose',
        fallback: 'ダイアログを閉じる',
        phase: 'capture',
        whenFocused: 'always',
        stopPropagation: true,
    },

    // ---- explorer --------------------------------------------------------
    {
        id: 'explorer.focusSearch',
        scope: 'explorer',
        group: 'explorerAction',
        keys: ['Mod+F'],
        labelKey: 'shortcuts.keys.explorerFocusSearch',
        fallback: 'ファイル名で検索（ブラウザの検索より優先）',
        // Explorer moves focus into its search box from anywhere in the window,
        // typing position included.
        whenFocused: 'always',
    },
    {
        id: 'explorer.viewGrid',
        scope: 'explorer',
        group: 'explorerView',
        keys: [
            'Mod+Shift+Digit1', 'Mod+Shift+Digit2', 'Mod+Shift+Digit3', 'Mod+Shift+Digit4',
            'Mod+Shift+Numpad1', 'Mod+Shift+Numpad2', 'Mod+Shift+Numpad3', 'Mod+Shift+Numpad4',
        ],
        helpKeys: ['Mod+Shift+Digit1', 'Mod+Shift+Digit2', 'Mod+Shift+Digit3', 'Mod+Shift+Digit4'],
        labelKey: 'shortcuts.keys.explorerViewGrid',
        fallback: 'グリッド表示',
    },
    {
        id: 'explorer.viewList',
        scope: 'explorer',
        group: 'explorerView',
        keys: [
            'Mod+Shift+Digit5', 'Mod+Shift+Digit6', 'Mod+Shift+Digit7', 'Mod+Shift+Digit8',
            'Mod+Shift+Numpad5', 'Mod+Shift+Numpad6', 'Mod+Shift+Numpad7', 'Mod+Shift+Numpad8',
        ],
        helpKeys: ['Mod+Shift+Digit5', 'Mod+Shift+Digit6', 'Mod+Shift+Digit7', 'Mod+Shift+Digit8'],
        labelKey: 'shortcuts.keys.explorerViewList',
        fallback: 'リスト表示',
    },
    {
        id: 'explorer.goUp',
        scope: 'explorer',
        group: 'explorerNav',
        keys: ['Alt+ArrowUp'],
        labelKey: 'shortcuts.keys.explorerGoUp',
        fallback: '上の階層へ移動',
    },
    {
        id: 'explorer.historyBack',
        scope: 'explorer',
        group: 'explorerNav',
        keys: ['Alt+ArrowLeft'],
        labelKey: 'shortcuts.keys.explorerHistoryBack',
        fallback: '戻る',
    },
    {
        id: 'explorer.historyForward',
        scope: 'explorer',
        group: 'explorerNav',
        keys: ['Alt+ArrowRight'],
        labelKey: 'shortcuts.keys.explorerHistoryForward',
        fallback: '進む',
    },
    {
        id: 'explorer.details',
        scope: 'explorer',
        group: 'explorerAction',
        keys: ['Alt+Enter'],
        labelKey: 'shortcuts.keys.explorerDetails',
        fallback: '詳細を表示',
    },
    {
        id: 'explorer.rename',
        scope: 'explorer',
        group: 'explorerAction',
        keys: ['F2'],
        labelKey: 'shortcuts.keys.explorerRename',
        fallback: '名前を変更',
    },
    {
        id: 'explorer.quickPreview',
        scope: 'explorer',
        group: 'explorerAction',
        keys: ['Space'],
        labelKey: 'shortcuts.keys.explorerQuickPreview',
        fallback: 'プレビューを開く（対応形式がなければ選択に追加）',
    },

    // The file grid keeps its own `onKeyDown`: those keys only make sense while
    // it holds focus, and the handler needs the selection state around it.
    // Listed here so the help sheet and the conflict check see them.
    {
        id: 'explorer.move',
        scope: 'explorer',
        group: 'explorerNav',
        keys: ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'],
        labelKey: 'shortcuts.keys.explorerMove',
        fallback: '選択を移動',
        reference: true,
    },
    {
        id: 'explorer.extendSelection',
        scope: 'explorer',
        group: 'explorerNav',
        keys: ['Shift+ArrowUp', 'Shift+ArrowDown', 'Shift+ArrowLeft', 'Shift+ArrowRight'],
        labelKey: 'shortcuts.keys.explorerExtendSelection',
        fallback: '選択範囲を広げる',
        reference: true,
    },
    {
        id: 'explorer.moveFocusOnly',
        scope: 'explorer',
        group: 'explorerNav',
        keys: ['Mod+ArrowUp', 'Mod+ArrowDown', 'Mod+ArrowLeft', 'Mod+ArrowRight'],
        labelKey: 'shortcuts.keys.explorerMoveFocusOnly',
        fallback: '選択はそのままフォーカスだけ移動',
        reference: true,
    },
    {
        id: 'explorer.edges',
        scope: 'explorer',
        group: 'explorerNav',
        keys: ['Home', 'End'],
        labelKey: 'shortcuts.keys.explorerEdges',
        fallback: '先頭 / 末尾へ移動',
        reference: true,
    },
    {
        id: 'explorer.open',
        scope: 'explorer',
        group: 'explorerAction',
        keys: ['Enter'],
        labelKey: 'shortcuts.keys.explorerOpen',
        fallback: '開く',
        reference: true,
    },
    {
        id: 'explorer.selectAll',
        scope: 'explorer',
        group: 'explorerAction',
        keys: ['Mod+A'],
        labelKey: 'shortcuts.keys.explorerSelectAll',
        fallback: 'すべて選択',
        reference: true,
    },
    {
        id: 'explorer.copy',
        scope: 'explorer',
        group: 'explorerAction',
        keys: ['Mod+C'],
        labelKey: 'shortcuts.keys.explorerCopy',
        fallback: '選択をコピー',
        reference: true,
    },
    {
        id: 'explorer.cut',
        scope: 'explorer',
        group: 'explorerAction',
        keys: ['Mod+X'],
        labelKey: 'shortcuts.keys.explorerCut',
        fallback: '選択を切り取り',
        reference: true,
    },
    {
        id: 'explorer.paste',
        scope: 'explorer',
        group: 'explorerAction',
        keys: ['Mod+V'],
        labelKey: 'shortcuts.keys.explorerPaste',
        fallback: '貼り付け（OSのファイルを優先）',
        reference: true,
    },
    {
        id: 'explorer.delete',
        scope: 'explorer',
        group: 'explorerAction',
        keys: ['Delete'],
        labelKey: 'shortcuts.keys.explorerDelete',
        fallback: 'ゴミ箱へ移動',
        reference: true,
    },
    {
        id: 'explorer.deleteImmediately',
        scope: 'explorer',
        group: 'explorerAction',
        keys: ['Shift+Delete'],
        labelKey: 'shortcuts.keys.explorerDeleteImmediately',
        fallback: '完全に削除',
        reference: true,
    },

    // ---- preview ---------------------------------------------------------
    {
        id: 'preview.close',
        scope: 'preview',
        group: 'preview',
        keys: ['Escape'],
        labelKey: 'shortcuts.keys.previewClose',
        fallback: 'プレビューを閉じる（全画面中はまず全画面を解除）',
        phase: 'capture',
        whenFocused: 'always',
        stopPropagation: true,
    },
    {
        id: 'preview.prevFile',
        scope: 'preview',
        group: 'preview',
        keys: ['Shift+P'],
        labelKey: 'shortcuts.keys.previewPrevFile',
        fallback: '前のファイル',
        // Holding the key steps through a folder.
        repeatable: true,
        whenFocused: 'controls',
        stopPropagation: true,
        hidden: true,
    },
    {
        id: 'preview.nextFile',
        scope: 'preview',
        group: 'preview',
        keys: ['Shift+N'],
        helpKeys: ['Shift+P', 'Shift+N'],
        labelKey: 'shortcuts.keys.previewStepFile',
        fallback: '前 / 次のファイル（プレイヤーにフォーカスがあっても有効）',
        // Holding the key steps through a folder.
        repeatable: true,
        whenFocused: 'controls',
        stopPropagation: true,
    },
    {
        id: 'preview.prev',
        scope: 'preview',
        group: 'preview',
        keys: ['ArrowLeft'],
        labelKey: 'shortcuts.keys.previewPrev',
        fallback: '前のファイル',
        // Holding the key steps through a folder.
        repeatable: true,
        // The players give the left / right arrows up so file navigation always
        // works; the handler still stands aside for a focused slider.
        whenFocused: 'controls',
        // The overlay has never swallowed the arrows: viewers that scroll keep
        // working when there is no neighbouring file.
        preventDefault: false,
        hidden: true,
    },
    {
        id: 'preview.next',
        scope: 'preview',
        group: 'preview',
        keys: ['ArrowRight'],
        helpKeys: ['ArrowLeft', 'ArrowRight'],
        labelKey: 'shortcuts.keys.previewStepFileArrows',
        // ComicViewer takes these over for page turns (a second `preview` scope).
        fallback: '前 / 次のファイル（再生中でも常に有効。漫画のビューアではページ送り）',
        // Holding the key steps through a folder.
        repeatable: true,
        whenFocused: 'controls',
        preventDefault: false,
    },
    {
        id: 'preview.togglePlay',
        scope: 'preview',
        group: 'preview',
        keys: ['Space'],
        labelKey: 'shortcuts.keys.previewTogglePlay',
        fallback: '再生 / 一時停止',
    },
    {
        id: 'preview.save',
        scope: 'preview',
        group: 'preview',
        keys: ['Mod+S'],
        labelKey: 'shortcuts.keys.previewSave',
        fallback: '保存（テキスト / drawio）',
        // Stays in the bubble phase: Ctrl+S is also the second stroke of the
        // editor's Ctrl+K Ctrl+S chord, which must win while it is pending.
        whenFocused: 'always',
    },
    {
        id: 'preview.zoomIn',
        scope: 'preview',
        group: 'preview',
        // `=` is the unshifted `+` on most layouts; the numpad reports `+`.
        keys: ['+', '='],
        labelKey: 'shortcuts.keys.previewZoomIn',
        fallback: '拡大',
        whenFocused: 'controls',
        repeatable: true,
        hidden: true,
    },
    {
        id: 'preview.zoomOut',
        scope: 'preview',
        group: 'preview',
        keys: ['-'],
        helpKeys: ['+', '-'],
        labelKey: 'shortcuts.keys.previewZoom',
        fallback: '拡大 / 縮小',
        whenFocused: 'controls',
        repeatable: true,
    },
    {
        id: 'preview.zoomFit',
        scope: 'preview',
        group: 'preview',
        keys: ['0'],
        labelKey: 'shortcuts.keys.previewZoomFit',
        fallback: '画面に合わせる',
        whenFocused: 'controls',
    },
    {
        id: 'preview.rotateRight',
        scope: 'preview',
        group: 'preview',
        keys: ['r'],
        labelKey: 'shortcuts.keys.previewRotateRight',
        fallback: '右に回転',
        whenFocused: 'controls',
        hidden: true,
    },
    {
        id: 'preview.rotateLeft',
        scope: 'preview',
        group: 'preview',
        keys: ['Shift+R'],
        helpKeys: ['r', 'Shift+R'],
        labelKey: 'shortcuts.keys.previewRotate',
        fallback: '右 / 左に回転（EXIFも書き換わる）',
        whenFocused: 'controls',
    },
    {
        id: 'preview.toggleInfo',
        scope: 'preview',
        group: 'preview',
        keys: ['i'],
        labelKey: 'shortcuts.keys.previewToggleInfo',
        fallback: 'メディア情報の開閉',
        whenFocused: 'controls',
    },
    {
        id: 'preview.download',
        scope: 'preview',
        group: 'preview',
        keys: ['d'],
        labelKey: 'shortcuts.keys.previewDownload',
        fallback: 'ダウンロード',
        whenFocused: 'controls',
    },
    {
        id: 'preview.toggleAiChat',
        scope: 'preview',
        group: 'preview',
        keys: ['Mod+L'],
        labelKey: 'shortcuts.keys.previewToggleAiChat',
        fallback: 'AIチャットの開閉',
        // Monaco binds Ctrl+L to line selection and stops the event on its own
        // node, so a bubble binding never hears it while the editor has focus.
        // Ctrl+L is the chat inside the editor too (editor-ai-chat-ctrl-l-2026-09-29.md).
        phase: 'capture',
        whenFocused: 'always',
        stopPropagation: true,
    },

    // ---- player ----------------------------------------------------------
    // The players register this scope (`usePlayerShortcuts` in
    // mediaShortcuts.ts): the video and audio players while focus is inside
    // them, the MIDI player while it is shown. They fire over the player's own
    // buttons and sliders, never while text is typed; a focused button keeps
    // Space and a focused slider keeps the arrows (the handlers decline).
    {
        id: 'player.togglePlay',
        scope: 'player',
        group: 'player',
        keys: ['Space', 'k'],
        labelKey: 'shortcuts.keys.playerTogglePlay',
        fallback: '再生 / 一時停止',
        whenFocused: 'controls',
    },
    {
        id: 'player.jump',
        scope: 'player',
        group: 'player',
        keys: ['j', 'l'],
        labelKey: 'shortcuts.keys.playerJump',
        fallback: '10秒 戻る / 進む（←/→ はファイル送りなのでシークはこちら）',
        whenFocused: 'controls',
        repeatable: true,
    },
    {
        id: 'player.volume',
        scope: 'player',
        group: 'player',
        keys: ['ArrowUp', 'ArrowDown'],
        labelKey: 'shortcuts.keys.playerVolume',
        fallback: '音量を上げる / 下げる',
        whenFocused: 'controls',
        repeatable: true,
    },
    {
        id: 'player.mute',
        scope: 'player',
        group: 'player',
        keys: ['m'],
        labelKey: 'shortcuts.keys.playerMute',
        fallback: 'ミュート',
        whenFocused: 'controls',
    },
    {
        id: 'player.fullscreen',
        scope: 'player',
        group: 'player',
        keys: ['f'],
        labelKey: 'shortcuts.keys.playerFullscreen',
        fallback: '全画面',
        whenFocused: 'controls',
    },
    {
        id: 'player.subtitles',
        scope: 'player',
        group: 'player',
        keys: ['c'],
        labelKey: 'shortcuts.keys.playerSubtitles',
        fallback: '字幕の表示切り替え',
        whenFocused: 'controls',
    },
    {
        id: 'player.transcript',
        scope: 'player',
        group: 'player',
        keys: ['t'],
        labelKey: 'shortcuts.keys.playerTranscript',
        fallback: '文字起こしパネルの開閉',
        whenFocused: 'controls',
    },
    {
        id: 'player.frameStep',
        scope: 'player',
        group: 'player',
        keys: [',', '.'],
        labelKey: 'shortcuts.keys.playerFrameStep',
        fallback: '1コマ戻る / 進む',
        whenFocused: 'controls',
        repeatable: true,
    },
    {
        id: 'player.playbackRate',
        scope: 'player',
        group: 'player',
        // By position, so a layout where Shift+comma is not `<` still steps.
        keys: ['Shift+Comma', 'Shift+Period'],
        helpKeys: ['Shift+,', 'Shift+.'],
        labelKey: 'shortcuts.keys.playerPlaybackRate',
        fallback: '再生速度を下げる / 上げる',
        whenFocused: 'controls',
        repeatable: true,
    },
    {
        id: 'player.seekFraction',
        scope: 'player',
        group: 'player',
        keys: ['Digit0', 'Digit1', 'Digit2', 'Digit3', 'Digit4', 'Digit5', 'Digit6', 'Digit7', 'Digit8', 'Digit9'],
        labelKey: 'shortcuts.keys.playerSeekFraction',
        fallback: '再生位置を 0〜90% へジャンプ',
        whenFocused: 'controls',
        repeatable: true,
    },
    {
        id: 'player.edges',
        scope: 'player',
        group: 'player',
        keys: ['Home', 'End'],
        labelKey: 'shortcuts.keys.playerEdges',
        fallback: '先頭 / 末尾へ',
        whenFocused: 'controls',
        repeatable: true,
    },
];

export const SHORTCUTS_BY_ID = new Map(SHORTCUT_DEFINITIONS.map((definition) => [definition.id, definition]));

export const SHORTCUTS_BY_SCOPE = SHORTCUT_DEFINITIONS.reduce((byScope, definition) => {
    const bucket = byScope.get(definition.scope);
    if (bucket) bucket.push(definition);
    else byScope.set(definition.scope, [definition]);
    return byScope;
}, new Map<ShortcutScopeName, ShortcutDefinition[]>());

/**
 * Two bindings in one scope that answer to the same stroke would make dispatch
 * depend on table order. Reported once at import time in development.
 */
export const findShortcutConflicts = () => {
    const seen = new Map<string, string>();
    const conflicts: string[] = [];

    for (const definition of SHORTCUT_DEFINITIONS) {
        for (const stroke of definition.keys) {
            const slot = `${definition.scope}:${stroke}`;
            const owner = seen.get(slot);
            if (owner) conflicts.push(`${slot} is claimed by both ${owner} and ${definition.id}`);
            else seen.set(slot, definition.id);
        }
    }

    return conflicts;
};
