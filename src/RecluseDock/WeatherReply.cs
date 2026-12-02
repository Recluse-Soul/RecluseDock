using System.Runtime.Serialization;

namespace RecluseDock;

[DataContract]
public class WeatherReply
{
	[DataMember(Name = "current")]
	public WeatherCurrent Current;
}
