import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { CircleCheck, CircleX, PowerOff } from 'lucide-react';
import { AdminApiError } from '../../../api/client';
import type { AdminApi } from '../../../api/client';
import type { UnloadAnswer } from '../../../api/types';
import Dialog from '../../../components/Dialog';
import ErrorNote from '../../../components/ErrorNote';
import styles from './UnloadDialog.module.css';

/**
 * Asking the router to let one model go from memory (`POST /admin/endpoints/unload`), after a confirmation. It
 * can take up to half a minute (the router waits for the server to drop it), so the dialog says so and cannot be
 * closed while it waits. The answer is shown as it came: it went, or why it did not (a model in use is not let go).
 */
const UnloadDialog: React.FC<{
    api: AdminApi;
    rowId: string;
    name: string;
    onClose: (asked: boolean) => void;
}> = ({ api, rowId, name, onClose }) => {
    const { t } = useTranslation();
    const [phase, setPhase] = useState<'confirm' | 'running' | 'done'>('confirm');
    const [answer, setAnswer] = useState<UnloadAnswer>();
    const [error, setError] = useState<AdminApiError>();
    const ask = async () => {
        setPhase('running');
        try {
            setAnswer(await api.unloadEndpoint(rowId));
        } catch (caught) {
            setError(caught instanceof AdminApiError ? caught : new AdminApiError(0, 'unreachable'));
        }
        setPhase('done');
    };
    return (
        <Dialog role="alertdialog" title={t(phase === 'confirm' ? 'admin.servers.unload.title' : 'admin.servers.unload.titleAfter', { model: name })} busy={phase === 'running'} onClose={() => onClose(phase === 'done')}
            footer={phase === 'done' ? (
                <button type="button" className="ui-primary-action" onClick={() => onClose(true)}>{t('admin.common.close')}</button>
            ) : (
                <>
                    <button type="button" className="ui-secondary-action" disabled={phase === 'running'} onClick={() => onClose(false)}>{t('admin.common.cancel')}</button>
                    <button type="button" className={`ui-danger-solid ${styles.action}`} disabled={phase === 'running'} aria-busy={phase === 'running'} onClick={() => void ask()}>
                        <PowerOff size={16} aria-hidden="true" /> {t('admin.servers.unload.confirm')}
                    </button>
                </>
            )}>
            <div className={styles.body}>
                {phase === 'confirm' && (
                    <>
                        <p>{t('admin.servers.unload.body', { model: name })}</p>
                        <p className={styles.sub}>{t('admin.servers.unload.inUse')}</p>
                    </>
                )}
                {phase === 'running' && <p role="status">{t('admin.servers.unload.running')}</p>}
                {phase === 'done' && error && <ErrorNote error={error} />}
                {phase === 'done' && answer && (
                    <div className={`${styles.result} ${answer.released ? styles.ok : styles.refused}`} role="status">
                        {answer.released ? <CircleCheck size={18} aria-hidden="true" /> : <CircleX size={18} aria-hidden="true" />}
                        <div className={styles.resultText}>
                            <strong>{t(answer.released ? 'admin.servers.unload.released' : 'admin.servers.unload.notReleased')}</strong>
                            {answer.detail && <span>{answer.detail}</span>}
                        </div>
                    </div>
                )}
            </div>
        </Dialog>
    );
};

export default UnloadDialog;
