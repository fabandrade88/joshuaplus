/** Whether the phone app runs on Android. Only for what is said or done
 *  differently there. */
export const onAndroid = (): boolean => navigator.userAgent.includes("Android");
