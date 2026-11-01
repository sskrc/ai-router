/**
 * The classes a rendered document may carry (rehype-sanitize's `className`
 * rule in GrowiMarkdownPreview.tsx).
 *
 * Those markdown.css styles inside `.growi-markdown` (the Bootstrap names
 * GROWI documents are written with), and those the markdown plugins put on
 * (alerts, task lists, footnotes). Nothing else: the list was whole Bootstrap
 * families (`modal-*`, `position-*`, `z-*`, `overflow-*`, `flex-*`…), most
 * of which nothing in markdown.css styles, and some of which are the app's
 * own global classes. A `modal-backdrop` in a file or a chat reply drew the
 * app's dialog over the whole screen (security-review-fixes-2026-10-07.md SC-71).
 * markdownClasses.test.ts holds this against the app's stylesheets.
 */
const VARIANTS = 'primary|secondary|success|danger|warning|info|light|dark';

export const markdownClassNamePattern = new RegExp(
    '^(?:' +
        [
            'growi-md-alert(?:--[a-z]+)?',
            `alert(?:-(?:${VARIANTS}))?`,
            'badge',
            `bg-(?:${VARIANTS})`,
            'border(?:-0)?',
            `btn(?:-(?:${VARIANTS}|outline-primary|outline-secondary|sm|lg))?`,
            'card(?:-(?:body|footer|header|subtitle|text|title))?',
            'd-(?:block|flex|inline|inline-block|none)',
            'fst-italic',
            'fw-(?:bold|normal|semibold)',
            'gap-[1-3]',
            'lead',
            '[mp][tbxy]?-[0-3]',
            'rounded(?:-0|-circle)?',
            'shadow(?:-sm)?',
            'table(?:-(?:bordered|hover|sm|striped))?',
            `text-bg-(?:${VARIANTS})`,
            `text-(?:${VARIANTS}|body|center|end|muted|start)`,
            'contains-task-list',
            'task-list-item',
            'footnotes',
            'sr-only',
        ].join('|') +
        ')$',
);
