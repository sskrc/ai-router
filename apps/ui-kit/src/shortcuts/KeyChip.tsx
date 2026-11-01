import React from 'react';
import styles from './KeyChip.module.css';

/**
 * A key combination drawn as a keycap. Both shortcut sheets (the app-wide one
 * here and EditorShortcutHelp) use this one chip: they are read side by side
 * (this one points at that one in its footer note), so a drift between them
 * would read as a bug.
 */
const KeyChip: React.FC<{ children: React.ReactNode }> = ({ children }) => (
    <kbd className={styles.chip}>{children}</kbd>
);

export default KeyChip;
