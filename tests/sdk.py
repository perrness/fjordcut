"""Optional interoperability check with the unmodified Python MCP client SDK."""
import asyncio
import base64
import json
import sys
import tempfile
from pathlib import Path

from jsonschema import Draft202012Validator
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client


async def run(binary, root):
    server = StdioServerParameters(command=str(binary),args=["mcp","--root",str(root)])
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        project = str(Path(tmp).relative_to(root)/"Vlog.fjord")
        async with stdio_client(server) as (read,write), ClientSession(read,write) as session:
            info = await session.initialize()
            assert info.serverInfo.name=="fjordcut"
            tools = (await session.list_tools()).tools
            schemas={tool.name:tool.inputSchema for tool in tools}
            assert len(schemas)==25
            for schema in schemas.values():
                Draft202012Validator.check_schema(schema)

            async def call(name, /, **arguments):
                Draft202012Validator(schemas[name]).validate(arguments)
                result=await session.call_tool(name,arguments)
                assert not result.isError, result.content[0]
                if name=="preview_timeline":
                    frames=[item for item in result.content if item.type=="image"]
                    count = len(arguments.get("times_ms", []))
                    if "review_from" in arguments:
                        expected = 1 if arguments.get("view") == "sheet" and json.loads(result.content[0].text)["flagged"] else 0
                        assert len(frames)==expected,frames
                        return json.loads(result.content[0].text)
                    expected = dict(sheet=1, stats=0, frames=count*(2 if arguments.get("scopes") else 1))
                    assert len(frames)==expected[arguments.get("view","frames" if count else "sheet")]
                    for item in frames:
                        assert item.mimeType=="image/jpeg"
                        assert base64.b64decode(item.data, validate=True).startswith(b"\xff\xd8")
                return json.loads(result.content[0].text)

            assert any(f["path"]=="sky.mov" for f in await call("list_files"))
            assert (await call("create_project",project=project,name="Norge"))["revision"]==1
            sources = await call("import_media",project=project,revision=1,paths=["sky.mov","music.wav"])
            assert sources["media_ids"]==[1,2]
            edit=await call("edit_timeline",project=project,revision=2,edits=[
                dict(op="append",media=1,in_ms=125,out_ms=1200),
                dict(op="split",at_ms=520),
                dict(op="grade",id=0,look="travel",exposure=0.2),
                dict(op="add_overlay",text="Ålesund",style="postcard",at_ms=0,duration_ms=500),
                dict(op="add_sound",media=2,at_ms=0,volume=0.3)])
            assert edit["duration_ms"]==1075
            assert (await call("preview_timeline",project=project,times_ms=[250,700]))["revision"]==3
            stale=await session.call_tool("edit_timeline",dict(project=project,revision=2,edits=[
                dict(op="format",name="Unexpected")]))
            assert stale.isError
            assert (await call("get_project",project=project))["project"]["name"]=="Norge"
            # Atomic rollback across a preset, palette and a malformed curve.
            a,b = edit["created_ids_by_edit"][:2]
            for bad in [dict(red_curve=[[0,0],[0.5,0.7],[0.4,0.6],[1,1]]),
                        dict(blue_curve=[[0,0],[1,1.5]]),dict(lift=dict(x=0.95,y=0.75)),
                        dict(palette=dict(shadows="#00000G")),dict(through=a)]:
                error=await session.call_tool("edit_timeline",dict(project=project,revision=3,edits=[
                    dict(op="save_preset",id=a,name="Early"),
                    dict(op="grade",id=b,**bad)]))
                assert error.isError, bad
            snap = await call("get_project",project=project,limit=0)
            assert snap["revision"]==3 and snap["presets"]==[]
            await call("edit_timeline",project=project,revision=3,edits=[
                dict(op="grade",id=a,media=1,
                    palette=dict(shadows="#236E78",highlights="#FFD6A1",strength=0.4),
                    gamma=dict(x=0.2,y=-0.1,level=0.05),offset=dict(level=-0.02),
                    blue_curve=[[0,0],[0.5,0.6],[1,1]],red_curve=[[0,0],[1,0.9]]),
                dict(op="save_preset",id=a,name="Harbour"),
                dict(op="grade",id=b,preset="Harbour")])
            items=(await call("get_project",project=project,ids=[a,b,1]))["items"]
            grade=items[0]["clip"]["grade"]
            assert grade["exposure"]==0.2 and grade["wheels"]["gamma"]["x"]==0.2,grade
            assert (await call("get_project",project=project,preset="Harbour"))["grade"]==grade
            layers = await call("get_project",project=project,track="overlays",limit=1)
            assert layers["overlays"][0]["text"]=="Ålesund" and layers["next_offset"] is None
            sound = await call("get_project",project=project,track="sounds")
            assert sound["sounds"][0]["volume"]==0.3 and sound["sounds"][0]["media"]==2
            here = await call("get_project",project=project,at_ms=499)
            assert (here["id"],here["source_ms"],here["index"])==(a,624,0)
            assert here["sound_ids"]==[sound["sounds"][0]["id"]]
            assert here["overlay_ids"]==[layers["overlays"][0]["id"]]
            there = await call("get_project",project=project,at_ms=520)
            assert there["id"]==b and there["overlay_ids"]==[]
            for bad in [dict(at_ms=1075),dict(track="sounds",ids=[1]),dict(preset="Unknown")]:
                assert (await session.call_tool("get_project",dict(project=project,**bad))).isError
            assert items[1]["clip"]["grade"]==grade and items[2]["media"]["path"]=="sky.mov"
            assert grade["wheels"]["gain"]["x"]>0 and len(grade["curves"]["blue"])==3
            await call("preview_timeline",project=project,times_ms=[220],scopes=True)
            await call("preview_timeline",project=project,times_ms=[100,300,900],view="sheet")
            await call("preview_timeline",project=project)
            await call("preview_timeline",project=project,times_ms=[100,300,900],view="stats")
            trial=await call("audition",project=project,song=dict(media=2,in_ms=1700,volume=0.2),length_ms=250)
            assert trial["revision"]==4 and trial["trial"]["duration_ms"]==1075
            excerpt=await session.call_tool("audition",dict(project=project,from_ms=100,length_ms=100,audio=True))
            assert not excerpt.isError and excerpt.content[1].type=="audio"
            assert base64.b64decode(excerpt.content[1].data,validate=True).startswith(b"RIFF")
            audio = await call("inspect_media",path="music.wav",waveform=True)
            assert len(audio["audio_peaks"])==256 and max(audio["audio_peaks"])>0
            beat=(await call("inspect_media",path="pulse.wav",tempo=True))["tempo"]
            assert beat["bpm"]==120 and abs(beat["beat_offset_ms"]-130)<=10 and beat["alignment"]>0.94,beat
            assert (await call("inspect_media",path="music.wav",tempo=True))["tempo"] is None
            analysis=await call("analyze_music",project=project,revision=4,media=2,wait_ms=20000)
            assert analysis["status"]=="complete" and analysis["beats_ms"]==[] and analysis["bpm"] is None
            assert (await call("analyze_music",analysis_id=analysis["analysis_id"],limit=2))["next_offset"]==2
            print("Pass: click track, 120 BPM, first beat at",beat["beat_offset_ms"],"ms")
            study=await call("scan_footage",project=project,revision=4,interval_ms=500)
            sid=study["scan_id"]
            overview=await call("scan_status",scan_id=sid,wait_ms=15000,overview=True)
            assert len(overview["rows"])==4
            params=dict(project=project,revision=4,scan_id=sid,target_ms=700,dry_run=True)
            quiet=await call("assemble_vlog",**params,rhythm=dict(analysis_id=analysis["analysis_id"]))
            assert quiet["music"]["aligned_cuts"]==0
            directed=await call("assemble_vlog", **params,picks=[1,dict(sample_id=3,focus_ms=1040,duration_ms=250)])
            assert directed["would_replace"]==2
            proposal=await call("assemble_vlog",**params,sections=[dict(first=3,duration_ms=300),
                dict(first=1,last=4,duration_ms=400,keep=[2])],skip=[1],storyboard=2,preset="Harbour")
            cant_apply=await session.call_tool("assemble_vlog",dict(project=project,revision=4,draft_id=proposal["draft_id"]))
            assert cant_apply.isError and "replace_video" in cant_apply.content[0].text
            fork=str(Path(project).with_name("Copy.fjord"))
            copy=await call("create_project",project=fork,from_project=project,revision=4)
            assert copy["clip_count"]==2 and copy["revision"]==1 and copy["name"]=="Copy"
            await call("edit_timeline",project=fork,revision=1,edits=[
                dict(op="grade",id=a,copy_from=b,exposure=-1.2),
                dict(op="delete_preset",name="Harbour")])
            assert (await call("get_project",project=fork,limit=0))["presets"]==[]
            assert (await call("get_project",project=project,limit=0))["presets"]==["Harbour"]
            before=await call("get_project",project=fork,limit=0)
            await call("edit_timeline",project=fork,revision=before["revision"],edits=[
                dict(op="grade",id=b,look="neutral",master_curve=[[0,0],[1,0]])])
            report=await call("preview_timeline",project=fork,review_from=0,view="sheet")
            assert report["checked"]==2 and report["next_offset"] is None,report
            assert report["worst"][0]["id"]==b and "dark" in report["worst"][0]["flags"], report
            raw=await call("preview_timeline",project=fork,review_from=1,bypass_grade=True)
            assert raw["checked"]==1 and all("dark" not in row["flags"] for row in raw["worst"]),raw
            assert (await call("undo_redo",project=fork,revision=report["revision"]))["revision"]==4
            assert (await call("cancel_scan",scan_id=sid))["status"]=="cancelled"
            await call("import_media",project=fork,revision=4,paths=["fjord-view.mp4"])
            study=await call("scan_footage",project=fork,revision=5,interval_ms=1000)
            sid=study["scan_id"]
            status=await call("scan_status",scan_id=sid,overview=True,wait_ms=20000,images=False)
            assert status["samples"]==5 and status["vision"]=="on",status
            assert status.get("subject_counts"),status
            terms=status["rows"][-1][-1]
            assert isinstance(terms,list) and terms,status
            checks=await session.call_tool("scan_status",dict(scan_id=sid,subjects=terms,images=False))
            assert not checks.isError and len(checks.content)==1
            tagged=json.loads(checks.content[0].text)
            assert tagged["matches"]>=3 and tagged["rows"][-1][0]==5
            await call("assemble_vlog",project=fork,revision=5,scan_id=sid,dry_run=True,
                       target_ms=1000,prefer=terms,rhythm=dict(bpm=beat["bpm"],beat_offset_ms=beat["beat_offset_ms"]))
            print("Pass: local image tags, search and text-only result",terms)
            version=await call("project_versions",project=project,revision=4,action="save",name="Før klipp")
            listed=await call("project_versions",project=project,action="list")
            assert listed["revision"]==4 and listed["versions"]==[version["version"]]
            assert (await call("get_project",project=version["copy"],limit=0))["clip_count"]==2
            text_id = layers["overlays"][0]["id"]
            copied=await call("edit_timeline",project=project,revision=4,edits=[dict(op="copy",ids=[a,text_id])])
            assert copied["revision"]==4
            failed=await session.call_tool("edit_timeline",dict(project=project,revision=4,edits=[
                dict(op="cut",ids=[b]), dict(op="remove",id=99000)]))
            assert failed.isError
            pasted=await call("edit_timeline",project=project,revision=4,edits=[
                dict(op="paste",at_ms=1075),dict(op="paste_grade",ids=[b])])
            assert pasted["duration_ms"]==1595 and len(pasted["groups"]["0"])==2
            clip_id,title_id=pasted["groups"]["0"]
            pairs=(await call("get_project",project=project,ids=[clip_id,title_id]))["items"]
            assert pairs[0]["clip"]["grade"]==grade and pairs[1]["overlay"]["text"]=="Ålesund"
            assert pairs[1]["overlay"]["at_ms"]==1075
            await call("edit_timeline",project=project,revision=5,edits=[
                dict(op="cut",ids=[clip_id,title_id]),dict(op="duplicate",ids=[a,b])])
            assert (await call("get_project",project=project,limit=0))["clip_count"]==4
            applied=await call("project_versions",project=project,action="restore",revision=6,file=version["version"]["file"])
            assert applied["revision"]==7 and applied["duration_ms"]==1075
            assert (await call("undo_redo",project=project,revision=7))["revision"]==8
            assert (await call("get_project",project=project,limit=0))["clip_count"]==4
            assert (await call("undo_redo",project=project,revision=8,redo=True))["revision"]==9
            assert (await call("get_project",project=project,limit=0))["duration_ms"]==1075
            print("Pass: version, group copy, clipboard rollback, paste, cut, duplicate, restore and undo.")
            sound_id=edit["created_ids_by_edit"][4]
            annotated=await call("edit_timeline",project=project,revision=9,edits=[
                dict(op="marker",at_ms=500,label="Light"),dict(op="marker",at_ms=0,label="Start"),
                dict(op="split",id=text_id,at_ms=220),dict(op="split",id=sound_id,at_ms=300)])
            marker,early,title,second=annotated["created_ids_by_edit"]
            notes=await call("get_project",project=project,track="markers",limit=1)
            assert notes["next_offset"]==1 and notes["markers"][0]["id"]==early
            assert (await call("get_project",project=project,limit=0))["marker_count"]==2
            items=(await call("get_project",project=project,ids=[title,second,marker]))["items"]
            assert items[0]["overlay"]["duration_ms"]==280 and items[1]["sound"]["in_ms"]==300
            assert items[2]["marker"]["label"]=="Light"
            await call("edit_timeline",project=project,revision=10,edits=[
                dict(op="move",id=marker,at_ms=540),dict(op="remove",id=early)])
            notes=await call("get_project",project=project,track="markers")
            assert notes["markers"]==[dict(id=marker,at_ms=540,label="Light")]
            print("Pass: separate sound and title edits, timeline notes, paging, moves and removal.")
            # The entire project folder can move to a new volume. Leave the
            # old project untouched and repair the copy under a new root.
            import shutil
            with tempfile.TemporaryDirectory(dir=root) as moved:
                dest=Path(moved)
                src=dest/"media"
                src.mkdir()
                for leaf in ("sky.mov","music.wav"):
                    shutil.copyfile(root/leaf,src/leaf)
                shutil.copyfile(root/project,dest/"Movie.fjord")
                async with stdio_client(StdioServerParameters(command=str(binary),args=["mcp","--root",str(dest)])) as pipes:
                    async with ClientSession(*pipes) as other:
                        await other.initialize()
                        async def repair(bad=False,**kwargs):
                            r=await other.call_tool("relink_media",dict(project="Movie.fjord",**kwargs))
                            assert r.isError==bad,r.content[0]
                            if not bad:
                                return json.loads(r.content[0].text)
                        diagnosis=await repair()
                        assert diagnosis["revision"]==11 and diagnosis["missing"]==2
                        assert {m["name"] for m in diagnosis["items"]}=={"sky.mov","music.wav"}
                        assert str(root) not in json.dumps(diagnosis)
                        # Reject an escape, a different original and a stale revision.
                        await repair(True, revision=11, links=[dict(media=1,path="../sky.mov")])
                        await repair(True, revision=11, links=[dict(media=1,path="media/music.wav")])
                        await repair(True,revision=10,folder="media")
                        assert (await repair())["revision"]==11
                        plan=await repair(revision=11,folder="media",dry_run=True)
                        assert plan["revision"]==11 and plan["matched"]==2
                        fixed=await repair(revision=11,folder="media")
                        assert fixed["revision"]==12 and fixed["missing"]==0
                        reread=await other.call_tool("get_project",dict(project="Movie.fjord",compact=False))
                        movie=json.loads(reread.content[0].text)["project"]
                        assert movie["clips"][0]["grade"]==grade
                        assert movie["markers"][0]["label"]=="Light"
                        assert movie["media"][0]["path"]=="media/sky.mov"
                        (src/"sky.mov").rename(src/"renamed.mov")
                        renamed=await repair(revision=12,links=[dict(media=1,path="media/renamed.mov")])
                        assert renamed["revision"]==13 and renamed["missing"]==0
                        preview=await other.call_tool("preview_timeline",dict(project="Movie.fjord",times_ms=[350]))
                        assert not preview.isError and preview.content[-1].mimeType=="image/jpeg"
            print("Pass: reconnect moved project and renamed source without losing grades, titles and notes.")
            print(f"Pass: MCP {info.protocolVersion}, {len(tools)} schemas, grading, scans, contact sheets, scopes, copy, atomic rollback.")


if __name__=="__main__":
    asyncio.run(run(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve()))
