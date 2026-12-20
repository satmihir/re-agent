// Asset names are relative to the application's fixed asset directory.
export function assetLink(mount, path) {
  if (typeof path !== 'string' || !path) throw new Error('asset path required');
  return mount.prefix + '/assets/' + path;
}
