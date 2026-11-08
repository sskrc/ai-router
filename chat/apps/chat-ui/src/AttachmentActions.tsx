/**
 * What a file of the conversation offers beside its name: save it on the
 * device, and, in an app that gives a picker of a place
 * (`ChatHost.PlacePicker`), save it into the app (chat-files-2026-10-30.md
 * U6c). The conversation's files stay in the conversation until the user
 * chooses a place for one, here or by asking the model through a tool of the
 * app's: what the app keeps is the user's to order, so nothing is put there on
 * its own.
 */

import React, { useState, type ComponentType } from 'react';
import { useTranslation } from 'react-i18next';
import { Download, FolderInput } from 'lucide-react';
import { useChatHost, type ChatPlacePickerProps } from './chatHost';
import { hostWord } from './hostWords';
import { chatErrorMessage, useChatTransport } from './chatTransport';
import type { ChatAttachment } from './chatTypes';
import { serverFileId } from './chatAttachments';
import styles from './AttachmentActions.module.css';

type SaveState = { kind: 'idle' } | { kind: 'saving' } | { kind: 'saved'; place: string } | { kind: 'failed'; message: string };

/** "Save into the app": the place is chosen in the app's picker; the answer is said beside the button. */
const SaveIntoApp: React.FC<{ id: string; name: string; PlacePicker: ComponentType<ChatPlacePickerProps> }> = ({ id, name, PlacePicker }) => {
    const { t, i18n } = useTranslation();
    const host = useChatHost();
    const transport = useChatTransport();
    const [picking, setPicking] = useState(false);
    const [state, setState] = useState<SaveState>({ kind: 'idle' });
    const label = hostWord(host, i18n.language, 'save', name) ?? t('chat.attachments.save', { name });

    const save = async (place: string) => {
        setPicking(false);
        setState({ kind: 'saving' });
        try {
            const saved = await transport.saveAttachment(id, place);
            setState({ kind: 'saved', place: saved.place });
        } catch (error) {
            setState({ kind: 'failed', message: chatErrorMessage(error, t('chat.attachments.saveFailedUnknown')) });
        }
    };

    const said =
        state.kind === 'saving'
            ? t('chat.attachments.saving')
            : state.kind === 'saved'
              ? t('chat.attachments.saved', { place: state.place })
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
                <PlacePicker
                    isOpen
                    onClose={() => setPicking(false)}
                    pick="folder"
                    icon={<FolderInput size={20} />}
                    title={hostWord(host, i18n.language, 'saveTitle', name) ?? t('chat.attachments.saveTitle', { name })}
                    submitLabel={t('chat.attachments.saveSubmit')}
                    onPick={(picked) => void save(picked.place)}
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
 * sent), so `download` holds. Saving into the app is offered by an app that
 * gives a picker of a place (`ChatHost.PlacePicker`).
 */
const AttachmentActions: React.FC<AttachmentActionsProps> = ({ attachment, href }) => {
    const { t } = useTranslation();
    const { attachmentUrl } = useChatTransport();
    const { PlacePicker } = useChatHost();
    const id = PlacePicker ? serverFileId(attachment, attachmentUrl) : undefined;
    if (!href && !id) return null;
    const download = t('chat.attachments.download', { name: attachment.name });
    return (
        <span className={styles.actions}>
            {href && (
                <a className="ui-icon-button" href={href} download={attachment.name} aria-label={download} title={download}>
                    <Download size={15} />
                </a>
            )}
            {id && PlacePicker && <SaveIntoApp id={id} name={attachment.name} PlacePicker={PlacePicker} />}
        </span>
    );
};

export default AttachmentActions;
