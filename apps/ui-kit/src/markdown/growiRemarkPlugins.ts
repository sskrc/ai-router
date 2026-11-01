// Small remark plugins for GROWI-flavoured markdown, implemented against a
// minimal structural view of mdast so we do not depend on @types/mdast.

interface MdNode {
    type: string;
    name?: string;
    value?: string;
    url?: string;
    children?: MdNode[];
    position?: {
        start?: { offset?: number };
        end?: { offset?: number };
    };
    data?: {
        hName?: string;
        hProperties?: Record<string, unknown>;
        directiveLabel?: boolean;
        [key: string]: unknown;
    };
}

const ALERT_TYPES = ['note', 'tip', 'important', 'warning', 'caution'] as const;

export type AlertType = (typeof ALERT_TYPES)[number];

const ALERT_MARKER_PATTERN = new RegExp(`^\\[!(${ALERT_TYPES.join('|')})\\]\\s*`, 'i');

const transformAlertBlockquote = (node: MdNode): boolean => {
    if (node.type !== 'blockquote') return false;

    const firstParagraph = node.children?.[0];
    if (firstParagraph?.type !== 'paragraph' || !firstParagraph.children) return false;

    const firstText = firstParagraph.children[0];
    if (firstText?.type !== 'text' || typeof firstText.value !== 'string') return false;

    const match = ALERT_MARKER_PATTERN.exec(firstText.value);
    if (!match) return false;

    const alertType = match[1].toLowerCase() as AlertType;

    firstText.value = firstText.value.slice(match[0].length);
    if (!firstText.value) {
        firstParagraph.children.shift();
        // A hard break right after the marker would leave a dangling blank line.
        while (firstParagraph.children[0]?.type === 'break') {
            firstParagraph.children.shift();
        }
    }
    if (firstParagraph.children.length === 0) {
        node.children?.shift();
    }

    node.data = {
        ...node.data,
        hName: 'div',
        hProperties: {
            ...node.data?.hProperties,
            className: ['growi-md-alert', `growi-md-alert--${alertType}`],
        },
    };
    return true;
};

/**
 * GitHub-style alerts: a blockquote starting with [!NOTE] / [!TIP] /
 * [!IMPORTANT] / [!WARNING] / [!CAUTION] becomes a styled callout.
 */
export const remarkGrowiAlerts = () => (tree: MdNode) => {
    const walk = (node: MdNode) => {
        transformAlertBlockquote(node);
        node.children?.forEach(walk);
    };
    walk(tree);
};

const DIRECTIVE_ALERT_ALIASES: Record<string, AlertType> = {
    note: 'note',
    info: 'note',
    tip: 'tip',
    important: 'important',
    warning: 'warning',
    warn: 'warning',
    caution: 'caution',
    danger: 'caution',
};

const getDirectiveLabel = (node: MdNode): string | null => {
    const first = node.children?.[0];
    if (first?.type !== 'paragraph' || !first.data?.directiveLabel) return null;

    const collectText = (n: MdNode): string =>
        n.type === 'text' ? (n.value ?? '') : (n.children ?? []).map(collectText).join('');

    node.children?.shift();
    return collectText(first).trim() || null;
};

const restoreDirectiveSource = (node: MdNode, source: string | null): MdNode => {
    const start = node.position?.start?.offset;
    const end = node.position?.end?.offset;
    if (source !== null && typeof start === 'number' && typeof end === 'number') {
        return { type: 'text', value: source.slice(start, end) };
    }
    return { type: 'text', value: `:${node.name ?? ''}` };
};

const mergeAdjacentTextNodes = (children: MdNode[]): MdNode[] =>
    children.reduce<MdNode[]>((merged, child) => {
        const previous = merged[merged.length - 1];
        if (child.type === 'text' && previous?.type === 'text') {
            previous.value = (previous.value ?? '') + (child.value ?? '');
            return merged;
        }
        merged.push(child);
        return merged;
    }, []);

/**
 * GROWI directive-style alerts (:::note, :::tip[Custom Label], ...), parsed by
 * remark-directive. Directives with other names are restored to their literal
 * source text so that plain-text colons (e.g. emoji shortcodes such as
 * :white_check_mark:, which micromark also lexes as text directives) survive.
 */
export const remarkGrowiDirectives = () => (tree: MdNode, file?: { value?: unknown }) => {
    const source = typeof file?.value === 'string' ? file.value : null;

    const walk = (node: MdNode) => {
        if (!node.children) return;

        let touchedText = false;
        node.children = node.children.flatMap((child) => {
            if (child.type === 'containerDirective') {
                const alertType = DIRECTIVE_ALERT_ALIASES[child.name?.toLowerCase() ?? ''];
                if (!alertType) {
                    touchedText = true;
                    return [restoreDirectiveSource(child, source)];
                }
                const label = getDirectiveLabel(child);
                child.data = {
                    ...child.data,
                    hName: 'div',
                    hProperties: {
                        ...child.data?.hProperties,
                        className: ['growi-md-alert', `growi-md-alert--${alertType}`],
                        ...(label ? { dataAlertLabel: label } : {}),
                    },
                };
                walk(child);
                return [child];
            }

            if (child.type === 'textDirective' || child.type === 'leafDirective') {
                touchedText = true;
                return [restoreDirectiveSource(child, source)];
            }

            walk(child);
            return [child];
        });

        if (touchedText) {
            node.children = mergeAdjacentTextNodes(node.children);
        }
    };

    walk(tree);
};

// [[/path]], [[./relative]], [[label>/path]]
const WIKI_LINK_PATTERN = /\[\[(?:([^\]\n>]+)>)?([^\]\n]+?)\]\]/g;

const NO_WIKI_LINK_PARENTS = new Set(['link', 'linkReference', 'definition', 'image', 'imageReference']);

const splitWikiLinks = (value: string): MdNode[] | null => {
    WIKI_LINK_PATTERN.lastIndex = 0;
    const nodes: MdNode[] = [];
    let cursor = 0;
    let match: RegExpExecArray | null;

    while ((match = WIKI_LINK_PATTERN.exec(value)) !== null) {
        if (match.index > cursor) {
            nodes.push({ type: 'text', value: value.slice(cursor, match.index) });
        }
        const label = match[1]?.trim();
        const target = match[2].trim();
        nodes.push({
            type: 'link',
            url: target,
            children: [{ type: 'text', value: label || target }],
        });
        cursor = match.index + match[0].length;
    }

    if (nodes.length === 0) return null;

    if (cursor < value.length) {
        nodes.push({ type: 'text', value: value.slice(cursor) });
    }
    return nodes;
};

/**
 * GROWI flexible link syntax: [[/Sandbox]], [[./Math]], [[label>./Math]].
 */
export const remarkGrowiWikiLinks = () => (tree: MdNode) => {
    const walk = (node: MdNode) => {
        if (!node.children || NO_WIKI_LINK_PARENTS.has(node.type)) return;

        node.children = node.children.flatMap((child) => {
            if (child.type === 'text' && typeof child.value === 'string') {
                return splitWikiLinks(child.value) ?? [child];
            }
            walk(child);
            return [child];
        });
    };
    walk(tree);
};
