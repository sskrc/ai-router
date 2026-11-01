import { useTranslation } from 'react-i18next';
import styles from './MessageBoundary.module.css';

/** What stands where a message could not be drawn (`MessageBoundary`). */
export default function MessageFailed() {
    const { t } = useTranslation();
    return (
        <div className={styles.failed} role="alert">
            {t('chat.errors.messageRender')}
        </div>
    );
}
