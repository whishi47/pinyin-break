using System;
using System.Linq;
using System.Threading.Tasks;
using Windows.Foundation;
using Windows.Graphics.Imaging;
using Windows.Media.Capture;
using Windows.Media.Capture.Frames;
using Windows.Media.FaceAnalysis;
using Windows.Media.MediaProperties;

namespace PinyinBreak
{
    internal sealed class CameraPresence : IDisposable
    {
        private MediaCapture capture;
        private MediaFrameReader reader;
        private FaceDetector detector;
        private BitmapPixelFormat pixelFormat;
        private bool disposed;
        private bool activeOperation;
        private TimeSpan? lastFrame;

        public async Task Start()
        {
            activeOperation = true;
            try
            {
                if (!FaceDetector.IsSupported) throw new InvalidOperationException("这台电脑不支持摄像头人脸检测。");
                pixelFormat = FaceDetector.GetSupportedBitmapPixelFormats().First();
                detector = await Complete(FaceDetector.CreateAsync());
                if (disposed) return;
                capture = new MediaCapture();
                await Complete(capture.InitializeAsync(new MediaCaptureInitializationSettings
                {
                    StreamingCaptureMode = StreamingCaptureMode.Video,
                    MemoryPreference = MediaCaptureMemoryPreference.Cpu,
                    SharingMode = MediaCaptureSharingMode.SharedReadOnly
                }));
                if (disposed) return;
                MediaFrameSource source = capture.FrameSources.Values.FirstOrDefault(item =>
                    item.Info.SourceKind == MediaFrameSourceKind.Color && item.Info.MediaStreamType == MediaStreamType.VideoPreview)
                    ?? capture.FrameSources.Values.FirstOrDefault(item => item.Info.SourceKind == MediaFrameSourceKind.Color);
                if (source == null) throw new InvalidOperationException("找不到可用的彩色摄像头。");
                // 低分辨率足以判定画面中是否有人，并限制每次分析所需的内存。
                var size = new BitmapSize { Width = 320, Height = 240 };
                reader = await Complete(capture.CreateFrameReaderAsync(source, MediaEncodingSubtypes.Bgra8, size));
                if (disposed) return;
                if (await Complete(reader.StartAsync()) != MediaFrameReaderStartStatus.Success)
                    throw new InvalidOperationException("摄像头无法开始采集。");
            }
            finally
            {
                activeOperation = false;
                if (disposed) Release();
            }
        }

        public async Task<bool> HasFace()
        {
            if (disposed || reader == null) return false;
            activeOperation = true;
            try
            {
                using (MediaFrameReference frame = reader.TryAcquireLatestFrame())
                {
                    if (frame == null || frame.VideoMediaFrame == null) return false;
                    if (frame.SystemRelativeTime.HasValue && frame.SystemRelativeTime == lastFrame) return false;
                    lastFrame = frame.SystemRelativeTime;
                    using (SoftwareBitmap bitmap = frame.VideoMediaFrame.SoftwareBitmap)
                    {
                        if (bitmap == null) return false;
                        using (SoftwareBitmap pixels = SoftwareBitmap.Convert(bitmap, pixelFormat))
                        {
                            var faces = await Complete(detector.DetectFacesAsync(pixels));
                            return !disposed && faces.Count != 0;
                        }
                    }
                }
            }
            finally
            {
                activeOperation = false;
                if (disposed) Release();
            }
        }

        public void Dispose()
        {
            disposed = true;
            // 相机打开或检测尚未返回时，由相同操作的 finally 释放 WinRT 对象。
            if (!activeOperation) Release();
        }

        private void Release()
        {
            if (reader != null) reader.Dispose();
            if (capture != null) capture.Dispose();
            reader = null;
            capture = null;
            detector = null;
        }

        // 桌面版直接接收 WinRT 完成通知，延续代码仍在调用端的 WinForms 线程恢复。
        internal static Task<T> Complete<T>(IAsyncOperation<T> operation)
        {
            var task = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
            operation.Completed = (result, status) =>
            {
                if (status == AsyncStatus.Canceled) task.TrySetCanceled();
                else if (status == AsyncStatus.Error) task.TrySetException(result.ErrorCode);
                else
                {
                    try { task.TrySetResult(result.GetResults()); }
                    catch (Exception error) { task.TrySetException(error); }
                }
            };
            return task.Task;
        }

        private static Task Complete(IAsyncAction operation)
        {
            var task = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            operation.Completed = (result, status) =>
            {
                if (status == AsyncStatus.Canceled) task.TrySetCanceled();
                else if (status == AsyncStatus.Error) task.TrySetException(result.ErrorCode);
                else
                {
                    try { result.GetResults(); task.TrySetResult(true); }
                    catch (Exception error) { task.TrySetException(error); }
                }
            };
            return task.Task;
        }
    }
}
