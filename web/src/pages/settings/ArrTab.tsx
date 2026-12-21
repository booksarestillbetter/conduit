import { ArrInstances, arrSettingsKey } from '../../components/ArrInstances';
import { WatchFolders } from '../../components/WatchFolders';
import type { AppConfig } from '../../types';
import type { SettingsState } from './state';

/** Settings → the "arr" tab. */
export default function ArrTab({ s, config }: { s: SettingsState; config: AppConfig }) {
  const {
    setConfig,
    saving,
    savedArr,
    addingArr,
    setAddingArr,
    handleSave,
  } = s;
  return (
    <>
      <ArrInstances
        config={config}
        setConfig={setConfig}
        onSave={handleSave}
        saving={saving}
        dirty={arrSettingsKey(config) !== savedArr}
        adding={addingArr}
        setAdding={setAddingArr}
      />
      <div className="mt-6"><WatchFolders config={config} /></div>
    </>
  );
}
