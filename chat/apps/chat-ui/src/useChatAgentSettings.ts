import { useEffect, useState } from 'react';
import useEventCallback from '@sskrc/ui-kit/hooks/useEventCallback';
import { useChatHost } from './chatHost';
import { useChatTransport } from './chatTransport';
import { readAlwaysAllow, readChatPreference, writeAlwaysAllow, writeChatPreference } from './chatPreferences';
import { cameraOffered as chatCameraOffered } from './chatImagePolicy';
import { isRowScopedKey, keysInScope, type AlwaysAllowGrant } from './operationFollowUp';
import type { PermissionMode, ThinkingChoice, ThinkingEffort } from './chatTypes';
import type { AiStatus, ThinkingLevel } from '@sskrc/chat-types/chatApi';

/** How long a read of `/ai/status` may take. */
const STATUS_TIMEOUT_MS = 3000;

/** The tools before `/ai/status` answers: none told of. */
const NO_TOOLS: readonly string[] = [];

const savedPermissionMode = (userId: string | undefined): PermissionMode => (
    readChatPreference('permissionMode', userId) === 'full' ? 'full' : 'ask'
);

/** Thinking is on unless the user turned it off: the model's own default is to think. */
const savedThinking = (userId: string | undefined): boolean => readChatPreference('thinking', userId) !== 'off';

const LEVELS: readonly ThinkingLevel[] = ['minimal', 'low', 'medium', 'high', 'xhigh', 'max'];

/** The depth saved on this browser, or null (the row's own). */
const savedThinkingLevel = (userId: string | undefined): ThinkingLevel | null => {
    const saved = readChatPreference('thinkingLevel', userId);
    return LEVELS.find((level) => level === saved) ?? null;
};

/**
 * What a turn runs with: the model row, the permission mode and the
 * operation kinds the user said to always allow.
 *
 * The model row lives in the browser as the default a new conversation
 * starts on; the backend falls back to the `chat_default` row when the id is
 * absent or no longer in the table (llm-model-rows-2026-09-20.md). A
 * conversation keeps the model it was answered with, so picking one moves the
 * conversation on screen. Both choices are kept per user (chatPreferences.ts,
 * SC-70). `full` lets destructive tools run inside the turn, and the admin
 * can take it away (`ai_chat_full_access_enabled`; chat-agent-upgrade-2026-09-20.md).
 */
export const useChatAgentSettings = (
    activeSessionId: string | null,
    setSessionModel: (id: string, modelId: string | null) => Promise<void>,
) => {
    const { user, fullAccessEnabled } = useChatHost();
    const transport = useChatTransport();
    const userId = user?.id;
    const [status, setStatus] = useState<AiStatus | null>(null);
    const [modelId, setModelId] = useState<string>(() => readChatPreference('modelId', userId) || '');
    const [permissionMode, setPermissionMode] = useState<PermissionMode>(() => savedPermissionMode(userId));
    const [thinking, setThinking] = useState<boolean>(() => savedThinking(userId));
    const [thinkingLevel, setThinkingLevel] = useState<ThinkingLevel | null>(() => savedThinkingLevel(userId));
    // Another user (or the user arriving after the first render): their own
    // choices, not the ones on screen. Adjusted while rendering, before
    // anything is sent with the old ones.
    // "Always allow" clicks, kept for the tab (chat-ui-feedback-2026-10-29.md U3a).
    const [alwaysAllow, setAlwaysAllow] = useState<AlwaysAllowGrant[]>(() => readAlwaysAllow(userId));
    const [preferencesUser, setPreferencesUser] = useState(userId);
    if (preferencesUser !== userId) {
        setPreferencesUser(userId);
        setModelId(readChatPreference('modelId', userId) || '');
        setPermissionMode(savedPermissionMode(userId));
        setThinking(savedThinking(userId));
        setThinkingLevel(savedThinkingLevel(userId));
        setAlwaysAllow(readAlwaysAllow(userId));
    }
    // The spoken conversation's own thinking: it opens with "off" each time,
    // and what is picked during it is for it only and kept nowhere
    // (chat-voice-call-2026-10-24.md). Null while there is no conversation.
    const [spoken, setSpoken] = useState<{ thinking: boolean; level: ThinkingLevel | null } | null>(null);

    useEffect(() => {
        let mounted = true;
        // The backend answers from what its background rounds found, without
        // asking any server (ai-liveness-polling-2026-10-16.md), so this
        // waits no longer than any other read.
        const fetchStatus = async () => {
            try {
                const answer = await transport.fetchStatus({ timeoutMs: STATUS_TIMEOUT_MS });
                if (mounted) setStatus(answer);
            } catch {
                // A failed read keeps the rows read before: dropping them took
                // the model switcher away (chat-model-switcher-missing-2026-10-16.md).
            }
        };
        void fetchStatus();
        const timer = window.setInterval(fetchStatus, 30000);
        return () => {
            mounted = false;
            window.clearInterval(timer);
        };
    }, [transport]);

    const chat = status?.models.chat;
    const models = chat?.available ?? [];
    const activeModel = models.find((model) => model.id === modelId)
        || models.find((model) => model.chat_default)
        || models[0];
    // The header's line when the table has no rows: the service's own model.
    const statusModelLabel = chat?.model && chat.model !== 'none' ? `${chat.provider}/${chat.model}` : null;

    const voiceInput = status?.voice_input === true;
    const speechOutput = status?.speech_output === true;
    const tools = status?.tools ?? NO_TOOLS;
    const cameraOffered = chatCameraOffered(activeModel, models);
    const fullAccessAllowed = fullAccessEnabled;
    const effectivePermissionMode: PermissionMode = fullAccessAllowed ? permissionMode : 'ask';

    const selectModel = useEventCallback((id: string) => {
        setModelId(id);
        writeChatPreference('modelId', userId, id || null);
        if (activeSessionId) void setSessionModel(activeSessionId, id || null);
    });

    /** A conversation opened with the model it was answered on. */
    const adoptConversationModel = useEventCallback((id: string | null | undefined) => {
        if (id) setModelId(id);
    });

    /** False when the admin has taken full access away: nothing changes. */
    const togglePermissionMode = useEventCallback((): boolean => {
        if (!fullAccessAllowed) return false;
        const next: PermissionMode = permissionMode === 'full' ? 'ask' : 'full';
        setPermissionMode(next);
        writeChatPreference('permissionMode', userId, next);
        return true;
    });

    // The model menu's thinking steps (chat-features-2026-10-22.md T 2):
    // "off" only for a row that can be switched (`thinking: toggle`), then the
    // depths the admin offered, or "on" where it offered none.
    // During the spoken conversation the steps are its own.
    const thinkingOn = spoken ? spoken.thinking : thinking;
    const pickedLevel = spoken ? spoken.level : thinkingLevel;
    const thinkingSwitchable = activeModel?.thinking === 'toggle';
    const thinkingLevels = activeModel?.thinking_levels ?? [];
    // A saved depth this row does not offer (another row, an admin who took
    // it away) is the row's own again.
    const chosenLevel = pickedLevel && thinkingLevels.includes(pickedLevel) ? pickedLevel : null;
    // Before a pick, the row's own depth is the one checked, when it is a step.
    const rowLevel = activeModel?.thinking_level ?? null;
    const rowStep = rowLevel && thinkingLevels.includes(rowLevel) ? rowLevel : null;
    const thinkingEfforts: ThinkingEffort[] = [
        ...(thinkingSwitchable ? ['off' as const] : []),
        ...(thinkingLevels.length > 0 ? thinkingLevels : ['on' as const]),
    ];
    const thinkingEffort: ThinkingEffort | null = thinkingSwitchable && !thinkingOn
        ? 'off'
        : thinkingLevels.length > 0 ? chosenLevel ?? rowStep : 'on';
    const selectThinkingEffort = useEventCallback((effort: ThinkingEffort) => {
        const on = effort !== 'off';
        if (spoken) {
            setSpoken({ thinking: on, level: effort === 'off' || effort === 'on' ? spoken.level : effort });
            return;
        }
        setThinking(on);
        writeChatPreference('thinking', userId, on ? null : 'off');
        if (effort === 'off' || effort === 'on') return;
        setThinkingLevel(effort);
        writeChatPreference('thinkingLevel', userId, effort);
    });
    const resetThinking = useEventCallback(() => {
        if (spoken) {
            setSpoken({ thinking: true, level: null });
            return;
        }
        setThinking(true);
        writeChatPreference('thinking', userId, null);
        setThinkingLevel(null);
        writeChatPreference('thinkingLevel', userId, null);
    });

    /** The spoken conversation opened or closed. Called while rendering, as its phase changes. */
    const setSpokenConversation = (open: boolean) => {
        if (open && !spoken) setSpoken({ thinking: false, level: null });
        else if (!open && spoken) setSpoken(null);
    };

    // A read, a search or a delegation allowed for one model row is not
    // allowed for the next: such a key counts only in the conversation and on
    // the model it was given in (SD-73). It was dropped when either changed,
    // which a reload did too, since the conversation is not known at first.
    const grantScope = `${activeSessionId ?? ''}|${activeModel?.id ?? modelId}`;
    const allowKindAlways = useEventCallback((kind: string) => {
        const key = kind.trim();
        if (!key) return;
        const scope = isRowScopedKey(key) ? grantScope : null;
        setAlwaysAllow((grants) => (
            grants.some((grant) => grant.key === key && grant.scope === scope) ? grants : [...grants, { key, scope }]
        ));
    });
    useEffect(() => {
        writeAlwaysAllow(preferencesUser, alwaysAllow);
    }, [preferencesUser, alwaysAllow]);

    /** What a request sent now carries. */
    const current = useEventCallback(() => ({
        // The row the menu shows: the one picked, unless its server was found
        // down and the menu no longer lists it (ai-feature-availability-2026-10-27.md).
        modelId: activeModel?.id ?? (modelId || null),
        permissionMode: effectivePermissionMode,
        autoApproveKinds: keysInScope(alwaysAllow, grantScope),
        // Left out (the server's `None`, thinking on) unless this row can be switched.
        thinking: thinkingSwitchable ? thinkingOn : null,
        // Only a depth the row offers; the server checks it again.
        thinkingLevel: chosenLevel,
    }));

    return {
        models,
        activeModel,
        statusModelLabel,
        selectModel,
        voiceInput,
        speechOutput,
        tools,
        cameraOffered,
        adoptConversationModel,
        permissionMode: effectivePermissionMode,
        fullAccessAllowed,
        togglePermissionMode,
        thinking: {
            efforts: thinkingEfforts,
            effort: thinkingEffort,
            picked: (thinkingSwitchable && !thinkingOn) || chosenLevel !== null,
            select: selectThinkingEffort,
            reset: resetThinking,
        } satisfies ThinkingChoice,
        spokenConversation: spoken !== null,
        setSpokenConversation,
        allowKindAlways,
        current,
    };
};
