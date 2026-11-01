import React from 'react';
import { useShortcutScope, useShortcuts } from './context';

interface ShortcutModalScopeProps {
    /** Wires `Escape` to close. Omit when the dialog handles Escape itself. */
    onClose?: () => void;
    /** Lets a permanently mounted dialog declare when it is actually open. */
    enabled?: boolean;
}

/**
 * Drop this inside an open menu or popover to hand it the keyboard: while it
 * is mounted, nothing beneath it -- preview overlay, file explorer, app scope
 * -- sees a keystroke, and Escape runs `onClose`. A modal dialog does not need
 * it: `useModalLayer` holds the same scope while the dialog is open
 * (architecture-review-shortcuts-2026-10-18.md).
 */
const ShortcutModalScope: React.FC<ShortcutModalScopeProps> = ({ onClose, enabled = true }) => {
    const scope = useShortcutScope('modal', { enabled, exclusive: true });

    useShortcuts(scope, {
        'modal.close': onClose ? () => { onClose(); } : undefined,
    });

    return null;
};

export default ShortcutModalScope;
