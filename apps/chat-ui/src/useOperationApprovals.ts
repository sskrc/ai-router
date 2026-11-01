import { useChatTransport } from './chatTransport';
import useEventCallback from '@rag-system/ui-kit/hooks/useEventCallback';
import type { SourceItem, ToolTraceItem } from './chatTypes';
import { mergePresentedFiles, mergeSources, presentedFilesFromUploaded } from './chatMessages';
import { filesOf } from './chatStreamEvents';
import { chatJobId, type useChatJobs } from './useChatJobs';
import type { useChatThread } from './useChatThread';
import type { QuestionAnswer } from './operationFollowUp';

/** An approval card's operation, as the server sent it. */
type PendingOperation = NonNullable<ToolTraceItem['pending_operation']>;
type Json = Record<string, unknown>;

const record = (value: unknown): Json => (value && typeof value === 'object' && !Array.isArray(value) ? value as Json : {});
const str = (value: unknown) => (typeof value === 'string' && value ? value : undefined);
/** The first of `values` that is a list, as objects; the execute answer puts each list on the result or its `operation_result`. */
const firstList = (...values: unknown[]): Json[] => {
    const list = values.find(Array.isArray) as unknown[] | undefined;
    return (list ?? []).filter((item): item is Json => Boolean(item) && typeof item === 'object');
};

/**
 * The files an executed call filed in the conversation (an MCP call's
 * picture): the execute answer lists them as `generated`, on the result or
 * on its `operation_result`.
 */
export const filedBy = (result: Json, operationResult: Json) => {
    const onResult = filesOf(result.generated) ?? [];
    return onResult.length > 0 ? onResult : (filesOf(operationResult.generated) ?? []);
};

/**
 * The approval cards' two buttons, and a question card's answer. Executing
 * runs the operation on the server, files the jobs it started with the
 * transfer widget, settles the card (and the files and sources on its
 * message), and tells the model how it went; rejecting and answering settle
 * the card and tell the model. The card settles only while its conversation
 * is still on screen (PA-195).
 */
export const useOperationApprovals = (
    thread: ReturnType<typeof useChatThread>,
    jobs: ReturnType<typeof useChatJobs>,
) => {
    const transport = useChatTransport();
    const reject = useEventCallback((operation: PendingOperation) => {
        const origin = thread.operationOrigin();
        const operationId = String(operation.operation_id || '');
        thread.updateOperationCardIn(origin, operationId, (trace) => ({ ...trace, operation_status: 'rejected' }));
        void thread.sendFollowUp(origin, { operation_id: operationId, outcome: 'rejected' });
    });

    const execute = useEventCallback(async (operation: PendingOperation) => {
        // The click's view and card: the answer may come back minutes later,
        // with another conversation on screen (PA-195).
        const origin = thread.operationOrigin();
        const operationId = String(operation.operation_id || '');
        thread.updateOperationCardIn(origin, operationId, (trace) => ({
            ...trace,
            operation_status: 'executing',
            operation_error: undefined,
        }));

        try {
            const result = record(await transport.executeOperation(operation));
            const meta = record(result.meta);
            const isObject = (value: unknown) => Boolean(value) && typeof value === 'object' && !Array.isArray(value);
            const operationResult = isObject(meta.operation_result)
                ? record(meta.operation_result)
                : isObject(result.operation_result) ? record(result.operation_result) : result;
            const resultJobs = firstList(result.jobs, operationResult.jobs);
            const resultUploaded = firstList(result.uploaded, operationResult.uploaded);
            const uploadedCount = typeof result.uploaded_count === 'number'
                ? result.uploaded_count
                : typeof operationResult.uploaded_count === 'number'
                    ? operationResult.uploaded_count
                    : (resultUploaded.length > 0 ? resultUploaded.length : undefined);
            // The transfer widget is the whole app's, not the conversation's:
            // the jobs are followed whichever thread is on screen.
            if (resultJobs.length > 0) jobs.registerJobs(resultJobs);
            // The first job is the one the card follows (an upscale's progress).
            const firstJob = resultJobs[0];
            const uploadedFiles = presentedFilesFromUploaded(resultUploaded);
            const sources = (Array.isArray(result.sources) ? result.sources : []) as SourceItem[];
            // The files the call filed in the conversation (an MCP call's picture): the card draws them as soon as it settles.
            const generated = filedBy(result, operationResult);
            thread.updateOperationCardIn(
                origin,
                operationId,
                (trace) => ({
                    ...trace,
                    ...(firstJob ? {
                        job_id: chatJobId(firstJob) || trace.job_id,
                        output_filename: str(firstJob.output_name) || trace.output_filename,
                        save_to_storage: typeof firstJob.save_to_storage === 'boolean' ? firstJob.save_to_storage : trace.save_to_storage,
                    } : {}),
                    operation_status: 'executed',
                    operation_result: operationResult,
                    operation_summary: typeof result.context === 'string' ? result.context : undefined,
                    pending_operation: undefined,
                    jobs: resultJobs.length > 0 ? resultJobs : trace.jobs,
                    uploaded: resultUploaded.length > 0 ? resultUploaded : trace.uploaded,
                    uploaded_count: uploadedCount,
                    generated: generated.length > 0 ? generated : trace.generated,
                }),
                (message) => ({
                    ...message,
                    presentedFiles: uploadedFiles.length > 0 ? mergePresentedFiles(message.presentedFiles, uploadedFiles) : message.presentedFiles,
                    sources: sources.length > 0 ? mergeSources(message.sources, sources) : message.sources,
                }),
            );
            void thread.sendFollowUp(origin, { operation_id: operationId, outcome: 'approved' });
        } catch (err) {
            const detail = err instanceof Error ? err.message : String(err);
            thread.updateOperationCardIn(origin, operationId, (trace) => ({
                ...trace,
                operation_status: 'error',
                operation_error: detail,
            }));
            void thread.sendFollowUp(origin, { operation_id: operationId, outcome: 'error' });
        }
    });

    // A question's answers: the card settles with them, and the follow-up
    // takes them to the server, which checks them against the question it
    // kept (chat-ask-user-2026-10-29.md).
    const answer = useEventCallback((operation: PendingOperation, answers: QuestionAnswer[]) => {
        const origin = thread.operationOrigin();
        const operationId = String(operation.operation_id || '');
        thread.updateOperationCardIn(origin, operationId, (trace) => ({
            ...trace,
            operation_status: 'answered',
            question_answers: answers,
        }));
        void thread.sendFollowUp(origin, { operation_id: operationId, outcome: 'answered', answers });
    });

    return { execute, reject, answer };
};
