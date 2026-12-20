export const isAndroidDevice = () => /android/i.test(navigator.userAgent);

export const isLinux = () =>
  typeof navigator !== "undefined" &&
  /linux/i.test(navigator.userAgent) &&
  !/android/i.test(navigator.userAgent);
