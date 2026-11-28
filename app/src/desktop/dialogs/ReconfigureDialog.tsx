import type { Installation } from '../../data/model';
import { Modal } from '../../ui/Modal';

/**
 * Review and publish one installation rebind or relocation.
 *
 * Nothing is read or written until the user asks for a review and then
 * applies that exact reviewed plan.
 */
export function ReconfigureDialog({
  installation,
  onClose,
}: {
  installation: Installation;
  onClose: () => void;
}) {
  return (
    <Modal
      title="Change game location"
      onClose={onClose}
      label="Change game location"
      closeText="Close"
      footer={undefined}
    >
      <div className="stack stack--16">
        <section aria-label="Current installation">
          <dl className="kv">
            <dt>Installation</dt>
            <dd>{installation.label}</dd>
            <dt>Revision</dt>
            <dd className="mono">{installation.revision ?? '—'}</dd>
          </dl>
        </section>
        <p className="caption">
          Location changes are not wired yet. Nothing has been read or changed.
        </p>
      </div>
    </Modal>
  );
}
