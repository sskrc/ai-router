import React from 'react';
import { useTranslation } from 'react-i18next';
import { CloudOff } from 'lucide-react';

/** Why a service cannot be called: it is turned off, or it has no address. */
export type ServiceUnavailableReason = 'disabled' | 'unconfigured';

interface Props {
    /** The service in the reader's words. */
    serviceName: string;
    reason: ServiceUnavailableReason;
    /** Renders a smaller variant for corners and side panels. */
    compact?: boolean;
    /** What still works without the service, if anything. */
    detail?: string;
}

/**
 * The notice shown in place of something drawn by a service that cannot be
 * called. It knows nothing of the app's settings: `ExternalServiceUnavailable`
 * names the app's service for it, and the Markdown preview names the PlantUML
 * server it was told it has none of (`PlantUmlServerContext`).
 */
const ServiceUnavailableNotice: React.FC<Props> = ({ serviceName, reason, compact, detail }) => {
    const { t } = useTranslation();

    return (
        <div
            role="status"
            className={`external-service-unavailable${compact ? ' is-compact' : ''}`}
        >
            <CloudOff size={compact ? 20 : 32} aria-hidden />
            <div className="external-service-unavailable-title">
                {t('externalServices.unavailableTitle', { service: serviceName })}
            </div>
            <div className="external-service-unavailable-body">
                {reason === 'disabled'
                    ? t('externalServices.disabledBody')
                    : t('externalServices.unconfiguredBody')}
            </div>
            {detail && <div className="external-service-unavailable-detail">{detail}</div>}
        </div>
    );
};

export default ServiceUnavailableNotice;
