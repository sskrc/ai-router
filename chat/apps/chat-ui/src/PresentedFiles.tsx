/**
 * The files of the app's that an answer pointed at (a call of the app's tool,
 * a download's files), under it (ai-chat-presented-files-layout-2026-09-28.md).
 *
 * The chat draws them, and each piece the app gave adds one thing
 * (`ChatHost`, chat-product-split-2026-11-07.md G9): its viewer makes a card a
 * button that opens the file (`FilePreview`), its pictures replace the icon of
 * the kind and put pictures and videos in tiles (`FileThumbnail`), and its
 * list adds a button that shows the file there (`showInApp`). Without them a
 * card is the file's name, kind and size, and nothing to click.
 */

import React from 'react';
import { useTranslation } from 'react-i18next';
import { ExternalLink, File as FileIcon, FileText, Film, Folder, Image as ImageIcon, Music, type LucideIcon } from 'lucide-react';
import { useChatHost } from './chatHost';
import type { AppFile, FileKind } from './chatTypes';
import { appFileKind, presentedFileLayout } from './chatMessages';
import { formatBytes } from './chatAttachments';
import { hostWord } from './hostWords';
import styles from './PresentedFiles.module.css';

const KIND_ICONS: Record<FileKind, LucideIcon> = {
    folder: Folder,
    image: ImageIcon,
    video: Film,
    audio: Music,
    text: FileText,
    document: FileText,
};

interface PresentedFilesProps {
    items: AppFile[];
    /** Open `file` in the app's viewer, paging through `siblings`. */
    onOpenPreview: (file: AppFile, siblings: AppFile[]) => void;
}

// One line per fact: the note once per call, the place once when shared,
// pictures as thumbnails when the app draws them.
const PresentedFiles: React.FC<PresentedFilesProps> = ({ items, onOpenPreview }) => {
    const { t, i18n } = useTranslation();
    const host = useChatHost();
    const { FilePreview, FileThumbnail, showInApp } = host;
    if (items.length === 0) return null;
    const layout = presentedFileLayout(items, { tiles: Boolean(FileThumbnail) });
    const opens = (file: AppFile) => Boolean(FilePreview) && file.kind !== 'folder';
    const open = (file: AppFile) => onOpenPreview(file, layout.ordered);
    const picture = (file: AppFile, size: number) => {
        if (FileThumbnail) return <FileThumbnail file={file} size={size} />;
        const kind = appFileKind(file);
        const Icon = kind ? KIND_ICONS[kind] : FileIcon;
        return <Icon size={Math.min(size, 20)} aria-hidden />;
    };
    /** What the card says under the name: its kind and its size. */
    const facts = (file: AppFile) => {
        const kind = appFileKind(file);
        return [
            kind && kind !== 'folder' ? t(`chat.attachments.${kind}`) : '',
            typeof file.size === 'number' && kind !== 'folder' ? formatBytes(file.size) : '',
        ].filter(Boolean).join(' · ');
    };
    const showLabel = hostWord(host, i18n.language, 'showInApp') ?? t('chat.presentedFiles.openInApp');
    const showButton = (file: AppFile, className: string, iconSize: number) => showInApp && (
        <button
            type="button"
            onClick={() => showInApp(file)}
            aria-label={showLabel}
            title={showLabel}
            className={className}
        >
            <ExternalLink size={iconSize} />
        </button>
    );
    // The app's button sits on the picture's corner, so the name under it
    // gets the tile's whole width.
    const renderTile = (file: AppFile) => (
        <div key={file.id} className={styles.tile}>
            <div className={styles.tileFrame}>
                {opens(file) ? (
                    <button type="button" onClick={() => open(file)} title={file.place} aria-label={file.name} className={`${styles.tilePicture} ${styles.opens}`}>
                        {picture(file, 96)}
                    </button>
                ) : (
                    <div className={styles.tilePicture} title={file.place}>{picture(file, 96)}</div>
                )}
                {showButton(file, styles.tileShowButton, 11)}
            </div>
            <span title={file.place} className={`ui-text-ellipsis ${styles.tileName}`}>{file.name}</span>
        </div>
    );
    const renderRow = (file: AppFile) => {
        const place = layout.place === null ? file.place : undefined;
        const said = facts(file);
        const body = (
            <>
                <span className={styles.rowPicture}>{picture(file, 28)}</span>
                <span className={styles.rowText}>
                    <span className={`ui-text-ellipsis ${styles.rowName}`}>{file.name}</span>
                    {(said || place) && (
                        <span className={`ui-text-ellipsis ${styles.rowFacts}`}>{[said, place].filter(Boolean).join(' · ')}</span>
                    )}
                </span>
            </>
        );
        return (
            <div key={file.id} className={styles.fileRow}>
                {opens(file) ? (
                    <button type="button" onClick={() => open(file)} title={file.place} className={`${styles.rowMain} ${styles.opens}`}>
                        {body}
                    </button>
                ) : (
                    <div className={styles.rowMain} title={file.place}>{body}</div>
                )}
                {showButton(file, styles.rowShowButton, 13)}
            </div>
        );
    };
    return (
        <div className={styles.filesPanel}>
            <div className={styles.header}>
                <span className={styles.title}>
                    {t('chat.presentedFiles.titleWithCount', { count: items.length })}
                </span>
                {layout.place && (
                    <span title={layout.place} className={`ui-text-ellipsis ${styles.sharedPlace}`}>{layout.place}</span>
                )}
            </div>
            {layout.groups.map((group, groupIndex) => (
                <div key={groupIndex} className={styles.fileGroup}>
                    {group.note && <div className={styles.groupNote}>{group.note}</div>}
                    {/* Wrapping fixed-width tiles, not an auto-fill grid: the
                        bubble sizes to its content, and auto-fill inside a
                        content-sized box collapses to one column. */}
                    {group.tiles.length > 0 && <div className={styles.tileList}>{group.tiles.map(renderTile)}</div>}
                    {group.rows.length > 0 && <div className={styles.rowList}>{group.rows.map(renderRow)}</div>}
                </div>
            ))}
        </div>
    );
};

export default PresentedFiles;
