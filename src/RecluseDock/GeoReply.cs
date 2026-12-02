using System.Collections.Generic;
using System.Runtime.Serialization;

namespace RecluseDock;

[DataContract]
public class GeoReply
{
	[DataMember(Name = "results")]
	public List<GeoPlace> Results;
}
