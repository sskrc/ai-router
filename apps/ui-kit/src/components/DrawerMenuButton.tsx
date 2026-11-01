import React from 'react';
import { Menu } from 'lucide-react';
import { useTranslation } from 'react-i18next';

interface DrawerMenuButtonProps {
    onClick: () => void;
    /** Placement in the caller's header, added to the shared look. */
    className?: string;
}

/**
 * The button that opens the navigation drawer below the mobile breakpoint
 * (`.mobile-only-flex` hides it above). Every page header has one; it is one
 * component so that its look and its name are written once.
 */
const DrawerMenuButton: React.FC<DrawerMenuButtonProps> = ({ onClick, className }) => {
    const { t } = useTranslation();
    return (
        <button
            type="button"
            onClick={onClick}
            aria-label={t('common.openMenu')}
            title={t('common.openMenu')}
            className={className ? `mobile-only-flex glass ui-drawer-button ${className}` : 'mobile-only-flex glass ui-drawer-button'}
        >
            <Menu size={20} />
        </button>
    );
};

export default DrawerMenuButton;
