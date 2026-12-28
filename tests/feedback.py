"""Feedback over stdio. Two independent clients and an optional real UI."""
import base64
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from urllib.parse import quote
from workflow import Client,decode


def background(c,project,**filters):
    c.seq+=1
    c.proc.stdin.write(json.dumps(dict(jsonrpc="2.0",id=c.seq,method="tools/call",
        params=dict(name="get_feedback",arguments=dict(project=project,wait_ms=45000,**filters))))+"\n")
    c.proc.stdin.flush()
    return c.seq


def run(exe,root):
    with tempfile.TemporaryDirectory(dir=root) as tmp, Client(exe,root) as c, Client(exe,root) as other:
        project = str((Path(tmp)/"Øya #1.fjord").relative_to(root))
        common=dict(project=project)
        c.call("create_project",**common)
        c.call("import_media",**common,revision=1,paths=["sky.mov"])
        result=c.call("edit_timeline",**common,revision=2,edits=[dict(op="append",media=1,in_ms=125,out_ms=1625),dict(op="append",media=1,out_ms=500)])
        first,second=result["created_ids_by_edit"]
        empty=c.call("get_feedback",**common)
        start=time.monotonic()
        assert c.call("get_feedback",**common,wait_ms=170)==empty==dict(revision=3,notes=[])
        assert time.monotonic()-start>=0.16
        template=c.request("resources/templates/list",{})["resourceTemplates"][0]["uriTemplate"]
        link=dict(uri=template.replace("{project}",quote(project,safe="")))
        c.request("resources/subscribe",link)
        watch=background(c,project)
        # A waiting client can still ping, call another tool or cancel.
        assert c.request("ping",{})=={}
        c.request("notifications/cancelled",dict(requestId=watch))
        watch=background(c,project)
        assert c.call("get_project",**common,limit=0)["revision"]==3
        answer=other.call("edit_timeline",**common,revision=3,edits=[dict(op="comment",at_ms=600,pin=[0.6,0.4],text="Review?")])
        number=answer["created_ids_by_edit"][0]
        notification=json.loads(c.proc.stdout.readline())
        assert notification["method"]=="notifications/resources/updated" and notification["params"]==link,notification
        c.request("resources/unsubscribe",link)
        other.call("edit_timeline",**common,revision=4,edits=[dict(op="resolve",id=number,done=False)])
        response=json.loads(c.proc.stdout.readline())
        assert response.get("id")==watch,response
        inbox=json.loads(response["result"]["content"][0]["text"])
        entry=inbox["notes"][0]
        assert entry["id"]==number and entry["at_ms"]==600 and entry["source_ms"]==725 and entry["pin"]==[0.6,0.4]
        assert entry["file"]=="sky.mov" and entry["item_id"]==first and entry["source_end_ms"]==2000
        resource=c.request("resources/read",link)
        assert json.loads(resource["contents"][0]["text"])==inbox
        assert c.call("get_project",**common,limit=0)["open_feedback"]==1
        assert len(c.call("get_feedback",id=number,**common)["note"]["messages"])==1
        result=c.request("tools/call",dict(name="get_feedback",arguments=dict(**common,id=number,frame=True)))
        assert not result["isError"] and len(result["content"])==2
        preview=Path(tmp)/"pin.jpg"
        preview.write_bytes(base64.b64decode(result["content"][1]["data"]))
        raw=decode(preview,"-pix_fmt","rgb24","-f","rawvideo").stdout
        assert len(raw)==640*360*3
        def warm(x,y):
            i=(y*640+x)*3
            return raw[i]>180 and raw[i+1]>110 and raw[i+2]<130
        assert any(warm(x,144) for x in range(389,395))
        assert not warm(384,144) and not warm(327,144)
        edits=[dict(op="trim",id=first,out_ms=1950),dict(op="grade",id=first,saturation=1.13),
               dict(op="reply",id=number,text="Held the shot for 325 ms longer and added color.")]
        c.call("edit_timeline",**common,revision=5,edits=edits)
        assert c.call("get_feedback",**common)["notes"]==[]
        thread=c.call("get_feedback",**common,id=number)["note"]
        assert thread["status"]=="answered" and thread["out_ms"]==1950 and thread["saturation"]==1.13
        c.call("undo_redo",**common,revision=6)
        assert c.call("get_feedback",**common)["notes"]==inbox["notes"]
        c.call("edit_timeline",**common,revision=7,edits=[dict(op="remove",id=first)])
        note=c.call("get_feedback",**common)["notes"][0]
        assert note["detached"] and note["item_id"]!=second and "at_ms" not in note
        c.call("edit_timeline",**common,revision=8,edits=[dict(op="resolve",id=number)])
        assert c.call("get_feedback",**common,status="done")["notes"][0]["id"]==number
        assert not c.call("get_feedback",**common)["notes"]
        print("Pass: MCP feedback wait, ping, cancel, subscriptions, annotated frame, trim + grade + reply, undo and detached anchor.",flush=True)

if __name__=="__main__":
    run(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve())
