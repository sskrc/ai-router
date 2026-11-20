import React from 'react';
import { useTranslation } from 'react-i18next';
import { Trash2 } from 'lucide-react';
import Dialog from '../../../components/Dialog';
import type { RemovalReference } from './serverModel';
import styles from './RemovalDialog.module.css';

/**
 * Said before a removal that takes out a row something still names: the model sets that list it and the
 * access tokens whose usage rules list it, each by name. Saving anyway is the person's word; the router saves the
 * table either way and reports the sets it left short. `references` is empty when the lookup itself failed.
 */
const RemovalDialog: React.FC<{
    removed: number;
    references: RemovalReference[];
    lookupFailed: boolean;
    /** The removal takes a saved API key with it, which cannot be given back. */
    keyLost?: boolean;
    onCancel: () => void;
    onSave: () => void;
}> = ({ removed, references, lookupFailed, keyLost = false, onCancel, onSave }) => {
    const { t } = useTranslation();
    return (
        <Dialog role="alertdialog" title={t('admin.servers.removal.title', { count: removed })} onClose={onCancel}
            footer={(
                <>
                    <button type="button" className="ui-secondary-action" onClick={onCancel}>{t('admin.common.cancel')}</button>
                    <button type="button" className={`ui-danger-solid ${styles.action}`} onClick={onSave}>
                        <Trash2 size={16} aria-hidden="true" /> {t('admin.servers.removal.saveAnyway')}
                    </button>
                </>
            )}>
            <div className={styles.body}>
                {keyLost && <p>{t('admin.servers.removal.keyLost')}</p>}
                {lookupFailed ? (
                    <p>{t('admin.servers.removal.lookupFailed')}</p>
                ) : (
                    <>
                        <p>{t('admin.servers.removal.lead')}</p>
                        <ul className={styles.list}>
                            {references.map((reference) => (
                                <li key={reference.rowId} className={styles.row}>
                                    <strong className={styles.rowName}>{reference.row}</strong>
                                    <ul className={styles.where}>
                                        {reference.bundles.map((bundle) => (
                                            <li key={`b-${bundle.id}`}>
                                                {t('admin.servers.removal.inBundle', { name: bundle.label || bundle.id })}
                                                {bundle.emptied && <span className={styles.emptied}> {t('admin.servers.removal.emptied')}</span>}
                                            </li>
                                        ))}
                                        {reference.tokens.map((token) => (
                                            <li key={`t-${token.id}`}>{t('admin.servers.removal.inToken', { name: token.name })}</li>
                                        ))}
                                    </ul>
                                </li>
                            ))}
                        </ul>
                        <p className={styles.sub}>{t('admin.servers.removal.after')}</p>
                    </>
                )}
            </div>
        </Dialog>
    );
};

export default RemovalDialog;
