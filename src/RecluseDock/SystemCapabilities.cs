using System;
using System.Threading.Tasks;

namespace RecluseDock;

/// <summary>
/// 系统功能能力缓存：程序启动时在后台线程检测一次并缓存结果。
/// 控制中心、灵动岛等 UI 模块据此决定是否显示对应功能，避免每次打开面板时
/// 从零开始检测（导致"先显示再消失"的闪烁和割裂感）。
/// </summary>
public static class SystemCapabilities
{
	public static bool WifiSupported { get; private set; }
	public static bool BluetoothSupported { get; private set; }
	public static bool BrightnessSupported { get; private set; }
	public static bool VolumeSupported { get; private set; }

	/// <summary>后台启动检测，不阻塞主线程。</summary>
	public static void DetectOnce()
	{
		Task.Run(() =>
		{
			try
			{
				// Wi-Fi / 蓝牙：通过 PowerShell 桥接查询（与 ControlCenterWindow 使用同一通道）
				using (ControlCenterBridge bridge = new ControlCenterBridge())
				{
					CcReply reply = bridge.State();
					ParseRadio(reply.Value, out _, out bool wifiSupported, out _, out bool btSupported);
					WifiSupported = wifiSupported;
					BluetoothSupported = btSupported;
				}
			}
			catch (Exception ex)
			{
				Store.Trace("SystemCapabilities radio detect failed: " + ex.Message);
				WifiSupported = false;
				BluetoothSupported = false;
			}

			// 亮度：WMI 查询 WmiMonitorBrightness，无内置显示器（台式机）返回 null
			try
			{
				BrightnessSupported = BrightnessCore.TryGet().HasValue;
			}
			catch (Exception ex)
			{
				Store.Trace("SystemCapabilities brightness detect failed: " + ex.Message);
				BrightnessSupported = false;
			}

			// 音量：CoreAudio 默认音频端点
			try
			{
				VolumeSupported = AudioCore.TryGetVolume(out _, out _);
			}
			catch (Exception ex)
			{
				Store.Trace("SystemCapabilities volume detect failed: " + ex.Message);
				VolumeSupported = false;
			}

			Store.Trace($"SystemCapabilities wifi={WifiSupported} bt={BluetoothSupported} brightness={BrightnessSupported} volume={VolumeSupported}");
		});
	}

	private static void ParseRadio(string value, out bool wifi, out bool wifiSupported, out bool bt, out bool btSupported)
	{
		wifi = false;
		bt = false;
		wifiSupported = true;
		btSupported = true;
		if (string.IsNullOrWhiteSpace(value))
		{
			return;
		}
		foreach (string part in value.Split('|'))
		{
			int idx = part.IndexOf(':');
			if (idx <= 0)
			{
				continue;
			}
			string key = part.Substring(0, idx);
			string val = part.Substring(idx + 1);
			if (key == "wifi")
			{
				wifi = val == "on";
				wifiSupported = val != "absent";
			}
			else if (key == "bt")
			{
				bt = val == "on";
				btSupported = val != "absent";
			}
		}
	}
}
