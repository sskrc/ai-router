/**
 * The timeline of one assistant message: the thinking line, the model's
 * checklist and the tool trace. Each call is one quiet line under the
 * answer's voice: what the model read stays behind the line's toggle, and
 * what the user is meant to see (pictures, files, jobs, cards to approve)
 * is drawn under it (chat-tool-trace-quiet-2026-10-28.md).
 *
 * Split out of `AIChat.tsx` (4,092 lines). Which panels are open is kept
 * here, per message: the row is keyed by its message, so a panel opened in
 * one conversation (or before an edit) does not open another message's panel
 * at the same position. The job lists and the approval actions come in as
 * props.
 */

import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AudioLines, Bot, ChevronDown, ChevronUp, Circle, CircleCheck, CircleDot, CircleX, Code2, ExternalLink, FilePen, FileText, FileVideo, FolderInput, Globe, Layers, ListChecks, Loader2, MessageCircleQuestion, Plug, Sparkles, Wrench, type LucideIcon } from 'lucide-react';
import GrowiMarkdownPreview from '@rag-system/ui-kit/markdown/GrowiMarkdownPreview';
import { useChatPictures } from './chatImagePolicy';
import { safeLink } from './safeLink';
import { useChatTransport } from './chatTransport';
import ZoomableImage from '@rag-system/ui-kit/components/ZoomableImage';
import SimulationCard from './SimulationCard';
import { CodeBlock } from './CodeBlock';
import MessageAttachments from './MessageAttachments';
import type { ChatAttachment, Message, RunCodeFigure, ToolTraceItem } from './chatTypes';
import { drawnSearchImages, generatedFilesOf } from './chatMessages';
import { jobOutputAttachments } from './chatAttachments';
import type { JobRow } from './useJobRows';
import type { QuestionAnswer } from './operationFollowUp';
import { isQuestionCard } from './askUser';
import { QuestionCard, QuestionOutcome } from './QuestionCard';
import ApprovalCardView from './ApprovalCard';
import { CardTarget, DiffPreview } from './CardBlocks';
import { useOpenPanels } from './openPanels';
import type { ToolClass, ToolJob } from '@rag-system/ai-types/chatTools';
import { StreamedThinking } from './ThinkingPanel';
import { awaitsUser, callEntries, durationText, foldRuns, operationStatus, runSummary, toolInfo, toolNameKey, type TimelineEntry } from './traceTimeline';
import { useChatHost, type ChatTools } from './chatHost';
import styles from './ToolTraceView.module.css';

/** An approval card's operation, as the server sent it. */
type PendingOperation = NonNullable<ToolTraceItem['pending_operation']>;

/** What a call that starts a job says while it runs (an upscale has its own lines). */
const RUNNING_LABELS: Record<ToolJob, string> = {
    yt_dlp: 'chat.progress.ytdlpRunning',
    conversion: 'chat.progress.ffmpegStarting',
    upscale: 'chat.progress.imageUpscaleStarting',
    generation: 'chat.progress.generationRunning',
    separation: 'chat.progress.separationStarting',
};

/** A finished call's icon, by the kind of tool; a tool outside the table (MCP) is a plug. */
const CLASS_ICONS: Record<ToolClass, LucideIcon> = {
    read: FileText,
    edit_text: FilePen,
    change_files: FolderInput,
    outbound: Wrench,
    web_search: Globe,
    http_request: Globe,
    code: Code2,
    delegate: Bot,
    bookkeeping: ListChecks,
    ask: MessageCircleQuestion,
};

/** A job's icon by its kind, as the transfer widget draws it (JobMonitoringWidget.tsx). */
const JOB_ICONS: Record<string, LucideIcon> = {
    conversion: FileVideo,
    upscale: Sparkles,
    separation: AudioLines,
    dubbing: AudioLines,
};

/** The last part of a path. */
const baseName = (path: string) => path.split('/').filter(Boolean).pop() || path;

/** A call's icon: turning while it runs, a cross when it failed, else the kind of tool. */
const CallIcon: React.FC<{ trace: ToolTraceItem; tools: ChatTools }> = ({ trace, tools }) => {
    if (trace.type === 'tool_start') return <Loader2 size={14} className={`animate-spin ${styles.lineIcon}`} />;
    if (trace.type === 'tool_error' || operationStatus(trace) === 'error') {
        return <CircleX size={14} className={`${styles.lineIcon} ${styles.lineIconFailed}`} />;
    }
    const toolClass = toolInfo(trace.tool, tools)?.class;
    const Icon = toolClass ? CLASS_ICONS[toolClass] : Plug;
    return <Icon size={14} className={styles.lineIcon} />;
};

/** A file a generation kept in the conversation, as a message's attachment. */
const generatedAttachment = (file: RunCodeFigure, attachmentUrl: (id: string) => string): ChatAttachment => ({
    id: file.id,
    kind: file.mime.startsWith('image/') ? 'image' : 'document',
    name: file.name,
    mime: file.mime,
    size: file.size,
    previewUrl: attachmentUrl(file.id),
});

// The model's checklist (`todo_write`), above the tool trace.
export const TodoList: React.FC<{ message: Message }> = ({ message }) => {
    const { t } = useTranslation();
    const todos = message.todos || [];
    if (todos.length === 0) return null;
    const completed = todos.filter((item) => item.status === 'completed').length;
    return (
        <div className={styles.todo}>
            <div className={styles.todoTitle}>
                <ListChecks size={13} />
                <span>{t('chat.todo.title')}</span>
                <span className={styles.todoCount}>{completed}/{todos.length}</span>
            </div>
            <ul className={styles.todoList}>
                {todos.map((item) => (
                    <li key={item.id} className={`${styles.todoItem}${item.status === 'completed' ? ` ${styles.todoItemCompleted}` : item.status === 'cancelled' ? ` ${styles.todoItemCancelled}` : item.status === 'in_progress' ? ` ${styles.todoItemInProgress}` : ''}`}>
                        {item.status === 'completed' ? <CircleCheck size={14} className={`${styles.todoIcon} ${styles.todoIconCompleted}`} />
                            : item.status === 'in_progress' ? (message.isStreaming ? <Loader2 size={14} className={`animate-spin ${styles.todoIcon} ${styles.todoIconInProgress}`} /> : <CircleDot size={14} className={`${styles.todoIcon} ${styles.todoIconInProgress}`} />)
                                : item.status === 'cancelled' ? <CircleX size={14} className={`${styles.todoIcon} ${styles.todoIconCancelled}`} />
                                    : <Circle size={14} className={`${styles.todoIcon} ${styles.todoIconPending}`} />}
                        <span>{item.content}</span>
                    </li>
                ))}
            </ul>
        </div>
    );
};

interface ToolTraceViewProps {
    traces: ToolTraceItem[];
    isMobile: boolean;
    jobRows: { rowFor: (jobId: string) => JobRow };
    onExecuteOperation: (operation: PendingOperation) => Promise<void>;
    onRejectOperation: (operation: PendingOperation) => void;
    /** A question's card answered (`ask_user`). */
    onAnswerQuestion: (operation: PendingOperation, answers: QuestionAnswer[]) => void;
    /** "Always allow": the operation kind runs without a click for the rest of the page session. */
    onAllowKindAlways: (kind: string) => void;
    onOpenVideoAt: (uuid: string, seconds: number) => void;
    /** A score a call made (a music generation's `.abc`), opened in the score viewer. */
    onOpenScore?: (attachment: ChatAttachment) => void;
    /** A stored message's cut items, put back whole (absent while a turn streams). */
    onLoadWhole?: () => Promise<void>;
    /** The turn is still streaming: the run of lines at the end stays open. */
    live?: boolean;
}

const ToolTraceView: React.FC<ToolTraceViewProps> = ({
    traces,
    isMobile,
    jobRows,
    onExecuteOperation,
    onRejectOperation,
    onAnswerQuestion,
    onAllowKindAlways,
    onOpenVideoAt,
    onOpenScore,
    onLoadWhole,
    live = false,
}) => {
    const { t } = useTranslation();
    // Thinking, calls, folded runs, diffs and arguments (collapsed until
    // asked for) and sub-agents.
    const panels = useOpenPanels();
    const transport = useChatTransport();
    const pictures = useChatPictures();
    const { tools } = useChatHost();
    if (!traces || traces.length === 0) return null;

    const toolName = (trace: ToolTraceItem) => {
        const key = toolNameKey(trace.tool, tools);
        return key ? t(key) : (trace.label || trace.tool);
    };
    const duration = (ms: number) => {
        const { key, value } = durationText(ms);
        return t(key, { value });
    };

    const renderTraceThinking = (trace: ToolTraceItem, traceIndex: number, live: boolean) => {
        const key = `${traceIndex}:thinking`;
        return (
            <StreamedThinking
                key={`thinking-${trace.step ?? 'x'}-${traceIndex}`}
                text={trace.content || ''}
                live={live}
                expanded={panels.isOpen(key)}
                onToggle={() => panels.toggle(key)}
            />
        );
    };

    const renderAssistantText = (trace: ToolTraceItem, traceIndex: number) => {
        const content = trace.content || '';
        if (!content.trim()) return null;
        return (
            <div
                key={`assistant-text-${trace.step ?? 'x'}-${traceIndex}`}
                className={`${styles.assistantText} ${trace.discarded ? styles.assistantTextDiscarded : ''}`}
            >
                {trace.discarded && (
                    <div className={styles.discardedNote}>
                        {t(`chat.discardedReply.${trace.discarded}`, { defaultValue: t('chat.discardedReply.default') })}
                    </div>
                )}
                <GrowiMarkdownPreview content={content} normalizeMathDelimiters zoomableMedia allowImageSrc={pictures.mayLoad} />
            </div>
        );
    };

    // While a call that starts a job runs (a generation kept in the chat
    // waits for its job): a moving bar and what it is doing.
    const renderInlineProgress = (trace: ToolTraceItem) => {
        const job = toolInfo(trace.tool, tools)?.job;
        if (!job || trace.type !== 'tool_start') return null;
        return (
            <div className={styles.inlineProgress}>
                <div className="ai-tool-progress-track">
                    <div className={`ai-tool-progress-bar is-indeterminate ${styles.inlineProgressBar} ${styles.progressRunning}`} />
                </div>
                <div className={styles.inlineProgressLabel}>{t(RUNNING_LABELS[job])}</div>
            </div>
        );
    };

    // The jobs a call started (`chat_job`), a row each: the kind's icon,
    // what it makes, where it stands, a bar while it runs and, once it is
    // done, the pictures, sounds and scores it made
    // (chat-media-output-and-noise-2026-10-28.md).
    const renderJobs = (trace: ToolTraceItem) => {
        if (!trace.jobs || trace.jobs.length === 0) return null;
        return (
            <div className={styles.jobList}>
                {trace.jobs.map((job, index) => {
                    const jobId = String(job.job_id || '');
                    const row = jobRows.rowFor(jobId);
                    const known = row.kind === 'known' ? row : undefined;
                    const kind = known?.jobKind ?? job.kind;
                    const Icon = (kind && JOB_ICONS[kind]) || Wrench;
                    const made = known?.outputs[0]?.name || job.output_name;
                    const from = job.source ? baseName(job.source) : known?.sourceName;
                    const active = known?.state === 'pending' || known?.state === 'running';
                    const status = !known
                        ? t(row.kind === 'gone' ? 'chat.progress.jobGone' : 'chat.progress.jobChecking')
                        : known.state === 'pending'
                            ? t('chat.progress.queued')
                            : known.state === 'running'
                                ? `${Math.round(known.progress)}%`
                                : known.state === 'completed'
                                    ? t('chat.progress.completed')
                                    : known.state === 'failed'
                                        ? t('chat.progress.failed')
                                        : t('jobs.cancelled');
                    const shown = known?.state === 'completed' ? jobOutputAttachments(known.outputs, transport.fileUrl) : [];
                    return (
                        <div key={jobId || index} className={styles.job}>
                            <div className={styles.jobLine}>
                                <Icon size={13} className={styles.jobIcon} />
                                <span className={`ui-text-ellipsis ${styles.jobName}`}>{made || from || toolName(trace)}</span>
                                {made && from && <span className={`ui-text-ellipsis ${styles.jobFrom}`}>{from}</span>}
                                <span className={known?.state === 'failed' ? styles.jobStatusFailed : styles.jobStatus}>{status}</span>
                            </div>
                            {active && (
                                <div className="ai-tool-progress-track">
                                    <div className={`${styles.jobBar} ${styles.progressRunning}`} style={{ width: `${known.progress}%` }} />
                                </div>
                            )}
                            {known?.state === 'failed' && known.error && (
                                <div className={styles.jobError}>{known.error}</div>
                            )}
                            {shown.length > 0 && <MessageAttachments items={shown} flush onOpenScore={onOpenScore} />}
                        </div>
                    );
                })}
            </div>
        );
    };

    // The card of an operation that waits for the user's click, or runs
    // after it (ApprovalCard.tsx). Settled, it is its call's line: what it
    // did opens from the line (renderOperationOutcome), a refusal or a
    // failure is said under it.
    const renderOperationCard = (trace: ToolTraceItem, traceIndex: number, nested = false) => {
        const status = operationStatus(trace);
        if (!awaitsUser(status)) return null;
        const operation = trace.pending_operation;
        // A question has its own card; a child never asks.
        if (isQuestionCard(operation)) {
            return operation && !nested ? <QuestionCard operation={operation} onAnswer={onAnswerQuestion} /> : null;
        }
        return (
            <ApprovalCardView
                trace={trace}
                panelKey={`${traceIndex}:${trace.agent_id || 'main'}`}
                panels={panels}
                busy={status === 'executing'}
                nested={nested}
                onExecute={onExecuteOperation}
                onReject={onRejectOperation}
                onAllowKindAlways={onAllowKindAlways}
            />
        );
    };

    // What a settled operation did (or would have done, when it failed), in
    // its line's body: the summary, the change and where it went.
    const renderOperationOutcome = (trace: ToolTraceItem, traceIndex: number) => {
        const status = operationStatus(trace);
        if (status !== 'executed' && status !== 'error') return null;
        const preview = (trace.operation_result?.preview || trace.pending_operation?.preview || {}) as Record<string, unknown>;
        const summary = (typeof preview.summary === 'string' && preview.summary) || trace.operation_summary;
        const path = trace.operation_result?.target?.path || trace.pending_operation?.target?.path;
        const diff = typeof preview.diff === 'string' && preview.diff.trim() ? preview.diff : '';
        if (!summary && !path && !diff) return null;
        return (
            <>
                {summary && <div>{summary}</div>}
                {diff && (
                    <DiffPreview
                        diff={diff}
                        panelKey={`${traceIndex}:${trace.agent_id || 'main'}:diff`}
                        panels={panels}
                        added={typeof preview.added_lines === 'number' ? preview.added_lines : undefined}
                        removed={typeof preview.removed_lines === 'number' ? preview.removed_lines : undefined}
                    />
                )}
                {path && (
                    <CardTarget label={t(status === 'executed' ? 'chat.operations.resultPath' : 'chat.operations.target')}>{path}</CardTarget>
                )}
            </>
        );
    };

    // What `run_code` did (chat-code-execution-2026-09-24.md): the Python it
    // ran and what that printed, behind the line's toggle -- the answer is
    // usually the chart, and the code is there for whoever wants to check
    // the arithmetic.
    const renderCodeRun = (trace: ToolTraceItem) => {
        if (toolInfo(trace.tool, tools)?.class !== 'code') return null;
        const output = trace.type === 'tool_start' ? undefined : trace.content;
        if (!trace.code && !output) return null;
        return (
            <>
                {trace.code && (
                    <>
                        <div className={styles.bodyLabel}>{t('chat.runCode.source')}</div>
                        <CodeBlock kind="source">{trace.code}</CodeBlock>
                    </>
                )}
                {output && (
                    <>
                        <div className={styles.bodyLabel}>{t('chat.toolTrace.output')}</div>
                        <CodeBlock kind="output">{output}</CodeBlock>
                    </>
                )}
            </>
        );
    };

    // The pictures `run_code` left, under its line. A tap opens one full
    // screen; a modified click still opens it in a new tab, as the link
    // always did.
    const renderCodeFigures = (trace: ToolTraceItem) => {
        if (toolInfo(trace.tool, tools)?.class !== 'code' || !trace.figures || trace.figures.length === 0) return null;
        return (
            <div className={styles.codeFigures}>
                {trace.figures.map((figure) => (
                    <ZoomableImage
                        key={figure.id}
                        className={styles.codeFigure}
                        imageClassName={styles.codeFigureImage}
                        href={transport.attachmentUrl(figure.id)}
                        src={transport.attachmentUrl(figure.id)}
                        alt={figure.name}
                        loading="lazy"
                    >
                        <div className={styles.codeFigureCaption}>{figure.name}</div>
                    </ZoomableImage>
                ))}
            </div>
        );
    };

    // Where a conversion, a download or an upscale reads and writes, behind the line's toggle.
    const renderJobDetails = (trace: ToolTraceItem) => {
        const upscale = toolInfo(trace.tool, tools)?.job === 'upscale' && (trace.job_id || trace.model_id || trace.scale || trace.output_filename);
        if (!(upscale || trace.source_path || trace.source_label || trace.target_format || typeof trace.save_to_storage === 'boolean')) return null;
        return (
            <div className={styles.jobDetails}>
                {upscale && (
                    <>
                        {trace.job_id && (
                            <div>{t('chat.toolTrace.jobId')}: {trace.job_id}</div>
                        )}
                        {trace.model_id && (
                            <div>{t('chat.toolTrace.model')}: {trace.model_id}</div>
                        )}
                        {typeof trace.scale === 'number' && (
                            <div>{t('chat.toolTrace.scale')}: {trace.scale}x</div>
                        )}
                        {trace.output_filename && (
                            <div>{t('chat.toolTrace.outputFilename')}: {trace.output_filename}</div>
                        )}
                    </>
                )}
                {(trace.source_path || trace.source_label) && (
                    <div>{t('chat.toolTrace.sourceFile')}: {trace.source_path || trace.source_label}</div>
                )}
                {trace.target_format && (
                    <div>{t('chat.toolTrace.targetFormat')}: {trace.target_format.toUpperCase()}</div>
                )}
                {typeof trace.save_to_storage === 'boolean' && (
                    <div>{t('chat.toolTrace.saveTo')}: {trace.save_to_storage ? t('chat.toolTrace.storage') : t('chat.toolTrace.temporaryDownload')}</div>
                )}
            </div>
        );
    };

    // `generate_image` / `generate_music` with `output=chat`: the files kept in
    // the conversation, shown here as the message's attachments are (the
    // model files them in a folder when asked, `save_chat_files`).
    const renderGeneratedFiles = (trace: ToolTraceItem) => {
        const files = generatedFilesOf(trace);
        if (files.length === 0) return null;
        return <MessageAttachments items={files.map((file) => generatedAttachment(file, transport.attachmentUrl))} flush onOpenScore={onOpenScore} />;
    };

    // `video_frames`: the stills the model looked at, each labelled with
    // its moment. A still from a stored video opens the video there.
    const renderVideoFrames = (trace: ToolTraceItem) => {
        // Frames a read tool took (a code run's pictures are in its own block).
        if (toolInfo(trace.tool, tools)?.class !== 'read' || !trace.figures || trace.figures.length === 0) return null;
        return (
            <div className={styles.frameGrid}>
                {trace.figures.map((figure) => {
                    const content = (
                        <>
                            <img src={transport.attachmentUrl(figure.id)} alt={figure.name} loading="lazy" />
                            <span className={styles.frameTime}>{figure.label || figure.name}</span>
                        </>
                    );
                    const sourceUuid = figure.source_uuid;
                    return sourceUuid ? (
                        <button
                            key={figure.id}
                            type="button"
                            className="chat-frame"
                            onClick={() => onOpenVideoAt(sourceUuid, figure.seconds ?? 0)}
                            title={t('chat.frames.openAt', { time: figure.label || '' })}
                        >
                            {content}
                        </button>
                    ) : (
                        <ZoomableImage
                            key={figure.id}
                            className="chat-frame"
                            href={transport.attachmentUrl(figure.id)}
                            src={transport.attachmentUrl(figure.id)}
                            alt={figure.name}
                            loading="lazy"
                        >
                            <span className={styles.frameTime}>{figure.label || figure.name}</span>
                        </ZoomableImage>
                    );
                })}
            </div>
        );
    };

    // A search's pictures: the thumbnails the server fetched and filed in
    // the conversation, each opening the page it is from. One it could not
    // fetch is not drawn (chat-ui-feedback-2026-10-29.md U7).
    const renderSearchImages = (trace: ToolTraceItem) => {
        const drawn = drawnSearchImages(trace, pictures);
        if (drawn.length === 0) return null;
        return (
            <div className={styles.searchImages}>
                <div className={styles.searchImageGrid}>
                    {drawn.map(({ image, src }, imageIndex) => {
                        const targetUrl = image.page_url || image.image_url;
                        const title = image.title || image.page_url || image.image_url || t('chat.toolTrace.imageFallback');
                        return (
                            <a
                                key={`${src}-${imageIndex}`}
                                href={safeLink(targetUrl)}
                                target="_blank"
                                rel="noreferrer"
                                aria-label={title}
                                title={title}
                                className={styles.searchImageCard}
                            >
                                <div className={styles.searchImagePreview}>
                                    <img src={src} alt={title} loading="lazy" className={styles.searchImageThumbnail} />
                                    {image.page_url && (
                                        <div className={styles.searchImageLinkBadge}>
                                            <ExternalLink size={isMobile ? 10 : 11} />
                                        </div>
                                    )}
                                </div>
                                {!isMobile && (
                                    <div className={styles.searchImageCaption}>
                                        <div className={styles.searchImageTitle}>
                                            {title}
                                        </div>
                                        {(image.engine || image.category) && (
                                            <div className={styles.searchImageMeta}>
                                                {[image.engine, image.category].filter(Boolean).join(' · ')}
                                            </div>
                                        )}
                                    </div>
                                )}
                            </a>
                        );
                    })}
                </div>
            </div>
        );
    };

    // One `task` sub-agent: header (status, model, steps), then its own
    // tool events and report folded underneath.
    const renderSubagent = (trace: ToolTraceItem, traceIndex: number) => {
        const info = trace.subagent;
        const key = `${traceIndex}:${trace.agent_id || 'agent'}:subagent`;
        const expanded = panels.isOpen(key);
        const status = info?.status || 'running';
        const statusLabel = status === 'running'
            ? t('chat.subagent.running')
            : status === 'error'
                ? t('chat.subagent.failed')
                : t('chat.subagent.done');
        const children = trace.children || [];
        return (
            <div key={`subagent-${trace.agent_id || traceIndex}`} className={styles.subagent} data-status={status}>
                <button
                    type="button"
                    className="chat-subagent-toggle"
                    onClick={() => panels.toggle(key)}
                    aria-expanded={expanded}
                >
                    {status === 'running' ? <Loader2 size={14} className="animate-spin" /> : status === 'error' ? <CircleX size={14} className={styles.subagentFailed} /> : <Bot size={14} />}
                    <span className={`ui-text-ellipsis ${styles.subagentTitle}`}>{trace.label || info?.description || t('chat.subagent.title')}</span>
                    <span className={`ui-text-ellipsis ${styles.subagentMeta}`}>
                        {[
                            info?.model_label,
                            info?.agent,
                            typeof info?.steps === 'number'
                                ? t('chat.subagent.steps', { steps: info.steps, calls: info.tool_calls ?? children.length })
                                : (children.length > 0 ? t('chat.subagent.steps', { steps: '…', calls: children.length }) : ''),
                            typeof trace.duration_ms === 'number' ? duration(trace.duration_ms) : '',
                        ].filter(Boolean).join(' · ')}
                    </span>
                    <span className={`${styles.subagentStatus}${status === 'error' ? ` ${styles.subagentStatusFailed}` : ''}`}>{statusLabel}</span>
                    {expanded ? <ChevronUp size={13} /> : <ChevronDown size={13} />}
                </button>
                {expanded && (
                    <div className={styles.subagentBody}>
                        {children.length > 0 && (
                            <div className={styles.subagentChildren}>
                                {callEntries(children).map((entry) => renderEntry(entry, true, status === 'running' ? children.length - 1 : -1))}
                            </div>
                        )}
                        {info?.report && (
                            <div className={styles.subagentReport}>
                                <GrowiMarkdownPreview content={info.report} normalizeMathDelimiters zoomableMedia allowImageSrc={pictures.mayLoad} />
                            </div>
                        )}
                        {info?.error && (
                            <div className={styles.subagentError}>{info.error}</div>
                        )}
                    </div>
                )}
            </div>
        );
    };

    // One call, one line: its icon, name, arguments and time. What the model
    // read (the output, a job's paths, a code run) opens from the line; what
    // the user is meant to see is drawn under it, at the name's indent.
    const renderCall = (trace: ToolTraceItem, index: number, nested: boolean) => {
        const key = `${index}:${trace.agent_id || 'main'}:call`;
        const open = panels.isOpen(key);
        const output = trace.type === 'tool_start' ? undefined : trace.summary;
        const codeRun = renderCodeRun(trace);
        const jobDetails = renderJobDetails(trace);
        const savedFiles = trace.uploaded_count !== undefined && trace.type === 'tool_result';
        const abridged = Boolean(trace.abridged && onLoadWhole);
        const operation = operationStatus(trace);
        const outcome = renderOperationOutcome(trace, index);
        const error = trace.error || (operation === 'error' ? trace.operation_error : undefined);
        const hasBody = Boolean(output || codeRun || jobDetails || savedFiles || abridged || outcome);
        const opens = hasBody || Boolean(error);
        const head = (
            <>
                <CallIcon trace={trace} tools={tools} />
                <span className={`ui-text-ellipsis ${styles.lineName}`}>{toolName(trace)}</span>
                {trace.detail && <span className={`ui-text-ellipsis ${styles.lineDetail}`}>{trace.detail}</span>}
                <span className={styles.lineEnd}>
                    {typeof trace.duration_ms === 'number' && duration(trace.duration_ms)}
                    {opens && (open ? <ChevronUp size={13} /> : <ChevronDown size={13} />)}
                </span>
            </>
        );
        return (
            <div key={`call-${index}`} className={styles.call}>
                {opens ? (
                    <button type="button" className={`ui-plain-button ${styles.line}`} onClick={() => panels.toggle(key)} aria-expanded={open}>
                        {head}
                    </button>
                ) : (
                    <div className={styles.line}>{head}</div>
                )}
                {error && (
                    <div className={open ? styles.callErrorWhole : styles.callError}>{error}</div>
                )}
                {operation === 'rejected' && (
                    <div className={styles.callNote}><span>{t('chat.operations.rejected')}</span></div>
                )}
                {open && hasBody && (
                    <div className={styles.callBody}>
                        {outcome}
                        {output && <pre className={styles.callOutput}>{output}</pre>}
                        {codeRun}
                        {jobDetails}
                        {savedFiles && (
                            <div>{t('chat.progress.savedFiles', { count: trace.uploaded_count })}</div>
                        )}
                        {abridged && onLoadWhole && <AbridgedNote chars={trace.abridged_chars} onLoad={onLoadWhole} />}
                    </div>
                )}
                <div className={styles.callShown}>
                    {trace.type === 'tool_start' && trace.progress && (
                        <div className={styles.toolProgressLine}>{trace.progress}</div>
                    )}
                    {renderCodeFigures(trace)}
                    {trace.simulation && <SimulationCard simulation={trace.simulation} />}
                    {renderGeneratedFiles(trace)}
                    {renderVideoFrames(trace)}
                    {renderSearchImages(trace)}
                    {!nested && renderInlineProgress(trace)}
                    {renderJobs(trace)}
                    {renderOperationCard(trace, index, nested)}
                    {isQuestionCard(trace.pending_operation) && (operation === 'answered' || operation === 'skipped') && (
                        <QuestionOutcome operation={trace.pending_operation} status={operation} answers={trace.question_answers} />
                    )}
                </div>
            </div>
        );
    };

    // Plain lines in a row, folded into one: how many calls, which tools,
    // how many failed and how long they took.
    const renderRun = (entry: Extract<TimelineEntry, { kind: 'run' }>) => {
        const key = `${entry.index}:run`;
        const open = panels.isOpen(key);
        const summary = runSummary(entry.entries);
        return (
            <div key={`run-${entry.index}`} className={styles.call}>
                <button type="button" className={`ui-plain-button ${styles.line}`} onClick={() => panels.toggle(key)} aria-expanded={open}>
                    <Layers size={14} className={styles.lineIcon} />
                    <span className={`ui-text-ellipsis ${styles.lineName}`}>{t('chat.toolTrace.run', { count: summary.calls })}</span>
                    <span className={`ui-text-ellipsis ${styles.lineDetail}`}>{summary.tools.map(toolName).join(t('chat.toolTrace.listSeparator'))}</span>
                    <span className={styles.lineEnd}>
                        {summary.failed > 0 && (
                            <span className={styles.runFailed}>{t('chat.toolTrace.runFailed', { count: summary.failed })}</span>
                        )}
                        {summary.durationMs > 0 && duration(summary.durationMs)}
                        {open ? <ChevronUp size={13} /> : <ChevronDown size={13} />}
                    </span>
                </button>
                {open && (
                    <div className={styles.runBody}>
                        {entry.entries.map((inner) => renderEntry(inner, false))}
                    </div>
                )}
            </div>
        );
    };

    // `writing`: the index of the item the model is still writing, the last
    // of a list that streams (-1 when none is).
    const renderEntry = (entry: TimelineEntry, nested: boolean, writing = -1): React.ReactNode => {
        if (entry.kind === 'run') return renderRun(entry);
        if (entry.kind === 'call') return renderCall(entry.trace, entry.index, nested);
        const { trace, index } = entry;
        return (
            <React.Fragment key={`item-${index}`}>
                {trace.type === 'thinking' && renderTraceThinking(trace, index, index === writing)}
                {trace.type === 'assistant_text' && renderAssistantText(trace, index)}
                {trace.type === 'tool_draft' && <ToolDraftLine trace={trace} name={toolName(trace)} />}
                {trace.type === 'subagent' && renderSubagent(trace, index)}
                {trace.abridged && onLoadWhole && <AbridgedNote chars={trace.abridged_chars} onLoad={onLoadWhole} />}
            </React.Fragment>
        );
    };

    return (
        <div className={styles.traceList}>
            {foldRuns(callEntries(traces), live, pictures, tools).map((entry) => renderEntry(entry, false, live ? traces.length - 1 : -1))}
        </div>
    );
};

/** A file the model is still writing: where, and how many lines so far. */
const ToolDraftLine: React.FC<{ trace: ToolTraceItem; name: string }> = ({ trace, name }) => {
    const { t } = useTranslation();
    const draft = trace.draft;
    if (!draft) return null;
    return (
        <div className={styles.line} role="status">
            <Loader2 size={14} className={`animate-spin ${styles.lineIcon}`} />
            <span className={`ui-text-ellipsis ${styles.lineName}`}>{name}</span>
            <span className={`ui-text-ellipsis ${styles.lineDetail}`}>
                {draft.target ? t('chat.toolDraft.writingTo', { path: draft.target }) : t('chat.toolDraft.preparing')}
            </span>
            <span className={styles.lineEnd}>{t('chat.toolDraft.lines', { count: draft.lines })}</span>
        </div>
    );
};

/**
 * Under a stored card the server cut on the way out: how much it left out,
 * and the button that fetches the message's whole trace
 * (chat-history-light-2026-10-23.md).
 */
const AbridgedNote: React.FC<{ chars?: number; onLoad: () => Promise<void> }> = ({ chars, onLoad }) => {
    const { t } = useTranslation();
    const [state, setState] = useState<'idle' | 'loading' | 'failed'>('idle');
    const load = () => {
        setState('loading');
        onLoad().then(() => setState('idle'), () => setState('failed'));
    };
    return (
        <div className={styles.abridgedNote}>
            <span>{t('chat.thinkingPanel.omitted', { count: chars ?? 0 })}</span>
            <button type="button" className={styles.abridgedLoad} onClick={load} disabled={state === 'loading'}>
                {state === 'loading' ? <Loader2 size={12} className="animate-spin" /> : null}
                {state === 'failed' ? t('chat.thinkingPanel.loadFailed') : t('chat.abridged.load')}
            </button>
        </div>
    );
};

export default ToolTraceView;
