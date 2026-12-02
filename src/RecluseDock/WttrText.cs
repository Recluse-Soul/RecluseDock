using System.Runtime.Serialization;

namespace RecluseDock;

[DataContract]
public class WttrText
{
	[DataMember(Name = "value")]
	public string Value;
}
