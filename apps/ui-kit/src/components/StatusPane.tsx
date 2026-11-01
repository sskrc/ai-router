import React from 'react';
import { AlertCircle, Loader2 } from 'lucide-react';

/**
 * "This pane is loading / failed / has nothing to show."
 *
 * Every viewer needs the same three states, and before this they were written
 * out by hand: 68 inline `style` blocks of the same full-height centred box,
 * across 13 different background values and 8 different reds, plus 28 more
 * that already used the class but repeated the icon markup
 * (frontend-style-plan-2026-09-15.md, 段 3).
 *
 * The shape lives in `.status-pane` in index.css; this component picks the
 * icon and the modifiers for the two shapes that account for almost all of
 * the call sites:
 *
 *   <StatusPane tone="loading">{t('preview.loadingPreview')}</StatusPane>
 *   <StatusPane tone="error">{message}</StatusPane>
 *
 * A pane with its own content (a retry button, a download link) uses the
 * class directly instead of this component.
 */
export type StatusTone = 'loading' | 'error' | 'info';

interface StatusPaneProps {
    /** Chooses the default icon and, for `error`, the text colour. */
    tone?: StatusTone;
    /**
     * Paint `--viewer-canvas` behind the pane. On by default because the
     * common caller is a viewer covering a half-drawn canvas; app chrome
     * (an empty photo grid, the error boundary) passes `filled={false}` so
     * the page shows through.
     */
    filled?: boolean;
    /**
     * The pane covers a MEDIA STAGE, not app chrome: fill with the fixed
     * `--media-ground` and write light ink, instead of the theme-following
     * `--viewer-canvas`. A 3D viewport, an image stage or an emulated screen
     * keeps its ground in every theme, so a themed pane over one flashes a
     * near-white panel across it while the light theme is on.
     */
    onMedia?: boolean;
    /** Icon above the message instead of beside it. Implied by `error`. */
    stacked?: boolean;
    /** Room for a message long enough to wrap. Implied by `error`. */
    padded?: boolean;
    /** Cover a viewer that has already rendered rather than replacing it. */
    overlay?: boolean;
    /** Replace the tone's icon, or pass `null` to drop it. */
    icon?: React.ReactNode;
    className?: string;
    children?: React.ReactNode;
}

const DEFAULT_ICON: Record<StatusTone, React.ReactNode> = {
    loading: <Loader2 size={24} className="animate-spin" />,
    error: <AlertCircle size={32} />,
    info: null,
};

const StatusPane: React.FC<StatusPaneProps> = ({
    tone = 'info',
    filled = true,
    onMedia,
    stacked,
    padded,
    overlay,
    icon,
    className,
    children,
}) => {
    // `error` is stacked and padded unless the caller says otherwise: an error
    // string wraps, and every hand-written one already did both.
    const isStacked = stacked ?? tone === 'error';
    const isPadded = padded ?? tone === 'error';
    const classes = [
        'status-pane',
        filled && (onMedia ? 'status-pane--on-media' : 'status-pane--filled'),
        isStacked && 'status-pane--stacked',
        isPadded && 'status-pane--padded',
        overlay && 'status-pane--overlay',
        tone === 'error' && 'status-pane--error',
        className,
    ]
        .filter(Boolean)
        .join(' ');

    const resolvedIcon = icon === undefined ? DEFAULT_ICON[tone] : icon;

    return (
        <div className={classes}>
            {resolvedIcon}
            {children !== undefined && children !== null && <span>{children}</span>}
        </div>
    );
};

export default StatusPane;
