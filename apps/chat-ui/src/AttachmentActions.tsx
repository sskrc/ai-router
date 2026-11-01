/**
 * What a file of the conversation offers beside its name: save it on the
 * device, and save it into a folder of the user's storage
 * (chat-files-2026-10-30.md U6c). The conversation's files stay in the
 * conversation until the user chooses a folder for one, here or by asking
 * the model (`save_chat_files`): the storage is a library the user keeps in
 * order, so nothing is put there on its own.
 */

import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Download, FolderInput } from 'lucide-react';
import { useChatHost } from './chatHost';
import { chatErrorMessage, useChatTransport } from './chatTransport';
import type { ChatAttachment } from './chatTypes';
import { serverFileId } from './chatAttachments';
import styles from './AttachmentActions.module.css';

type SaveState = { kind: 'idle' } | { kind: 'saving' } | { kind: 'saved'; path: string } | { kind: 'failed'; message: string };

/** "Save to folder": the folder is chosen in the picker; the answer is said beside the button. */
const SaveToFolder: React.FC<{ id: string; name: string }> = ({ id, name }) => {
    const { t } = useTranslation();
    const { PathPicker } = useChatHost();
    const transport = useChatTransport();
    const [picking, setPicking] = useState(false);
    const [state, setState] = useState<SaveState>({ kind: 'idle' });
    const label = t('chat.attachments.saveToFolder', { name });

    const save = async (parentPath: string) => {
        setPicking(false);
        setState({ kind: 'saving' });
        try {
            const saved = await transport.saveAttachment(id, parentPath);
            setState({ kind: 'saved', path: saved.path });
        } catch (error) {
            setState({ kind: 'failed', message: chatErrorMessage(error, t('chat.attachments.saveFailedUnknown')) });
        }
    };

    const said =
        state.kind === 'saving'
            ? t('chat.attachments.saving')
            : state.kind === 'saved'
              ? t('chat.attachments.saved', { path: state.path })
              : state.kind === 'failed'
                ? t('chat.attachments.saveFailed', { error: state.message })
                : '';
    return (
        <>
            <button
                type="button"
                className="ui-icon-button"
                aria-label={label}
                title={label}
                disabled={state.kind === 'saving'}
                onClick={() => setPicking(true)}
            >
                <FolderInput size={15} />
            </button>
            <span className={`ui-text-ellipsis ${styles.said}`} role="status" title={said}>
                {said}
            </span>
            {picking && (
                <PathPicker
                    isOpen
                    onClose={() => setPicking(false)}
                    pick="folder"
                    icon={<FolderInput size={20} />}
                    title={t('chat.attachments.saveTitle', { name })}
                    submitLabel={t('chat.attachments.saveSubmit')}
                    onPick={(picked) => void save(picked.path)}
                />
            )}
        </>
    );
};

interface AttachmentActionsProps {
    attachment: ChatAttachment;
    /** Where the bytes are, when this page can hand them to a download. */
    href?: string;
}

/**
 * The buttons at the end of a caption or a player's head. Every `href` is
 * this page's own (an attachment, a job's file, or the bytes of one just
 * sent), so `download` holds.
 */
const AttachmentActions: React.FC<AttachmentActionsProps> = ({ attachment, href }) => {
    const { t } = useTranslation();
    const { attachmentUrl } = useChatTransport();
    const id = serverFileId(attachment, attachmentUrl);
    if (!href && !id) return null;
    const download = t('chat.attachments.download', { name: attachment.name });
    return (
        <span className={styles.actions}>
            {href && (
                <a className="ui-icon-button" href={href} download={attachment.name} aria-label={download} title={download}>
                    <Download size={15} />
                </a>
            )}
            {id && <SaveToFolder id={id} name={attachment.name} />}
        </span>
    );
};

export default AttachmentActions;
