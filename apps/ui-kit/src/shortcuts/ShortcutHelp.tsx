import React from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { Keyboard, X } from 'lucide-react';
import { shortcutDefinitions, shortcutGroups, shortcutNotes } from './registry';
import { formatStrokes } from './keys';
import { useShortcutHelp } from './context';
import KeyChip from './KeyChip';
import styles from './ShortcutHelp.module.css';
import { useModalLayer } from '../hooks/useModalLayer';

// The app-wide counterpart to EditorShortcutHelp, generated from the registry
// so a new binding shows up here without anyone remembering to add a row.

const ShortcutHelp: React.FC = () => {
    const { t } = useTranslation();
    const { isOpen, close } = useShortcutHelp();
    const modalLayerRef = useModalLayer('all', { onEscape: close });

    if (!isOpen) return null;

    const definitions = shortcutDefinitions();
    const groups = shortcutGroups()
        .map((group) => ({
            ...group,
            rows: definitions.filter((definition) => definition.group === group.id && !definition.hidden),
        }))
        .filter((group) => group.rows.length > 0);

    return createPortal(
        <>
            <div
                onClick={close}
                data-modal-backdrop
                className={styles.backdrop}
            />
            <div
                ref={modalLayerRef}
                role="dialog"
                aria-modal="true"
                aria-label={t('shortcuts.title')}
                className={styles.dialog}
            >
                <div className={styles.panel}>
                    <div className={styles.header}>
                        <Keyboard size={18} color="var(--info)" />
                        <div className={styles.headerText}>
                            <div className={styles.title}>
                                {t('shortcuts.title')}
                            </div>
                            <div className={styles.subtitle}>
                                {t('shortcuts.subtitle')}
                            </div>
                        </div>
                        <button
                            type="button"
                            onClick={close}
                            className="ui-icon-button ui-icon-button--framed"
                            aria-label={t('common.close')}
                        >
                            <X size={15} />
                        </button>
                    </div>

                    <div className={styles.scrollBody}>
                        <div className={styles.groupColumns}>
                            {groups.map((group) => (
                                <section key={group.id} className={styles.group}>
                                    <h3 className={styles.groupTitle}>
                                        {t(group.titleKey, group.fallback)}
                                    </h3>
                                    <dl className={styles.shortcutList}>
                                        {group.rows.map((row) => (
                                            <div
                                                key={row.id}
                                                className={styles.shortcutRow}
                                            >
                                                <dt className={styles.shortcutKeys}>
                                                    <KeyChip>{formatStrokes(row.helpKeys ?? row.keys)}</KeyChip>
                                                </dt>
                                                <dd className={styles.shortcutLabel}>
                                                    {t(row.labelKey, row.fallback)}
                                                </dd>
                                            </div>
                                        ))}
                                    </dl>
                                </section>
                            ))}
                        </div>
                        {shortcutNotes().map((key) => (
                            <p key={key} className={styles.note}>
                                {t(key)}
                            </p>
                        ))}
                    </div>
                </div>
            </div>
        </>,
        document.body
    );
};

export default ShortcutHelp;
